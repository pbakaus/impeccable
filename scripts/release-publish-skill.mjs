#!/usr/bin/env node
/**
 * The release workflow's publish-skill steps (REN-2842). The skill bundle and
 * the npm package must carry the engine checksums, which exist only once the
 * engine is published, inside the approval-gated job on Windows. build-skill
 * built both archives on Linux; these steps patch the recorded checksums into
 * them in place (scripts/lib/archive-patch.mjs), so every other byte, mode
 * and line ending stays as built, then sign.
 *
 *   node scripts/release-publish-skill.mjs patch         --checksums <file> --zip <universal.zip> --tgz <impeccable-X.tgz>
 *   node scripts/release-publish-skill.mjs sign          --version X.Y.Z --zip <universal.zip>
 *   node scripts/release-publish-skill.mjs verify        --version X.Y.Z --zip <universal.zip> --sig <universal.zip.sig.json>
 *   node scripts/release-publish-skill.mjs npm-published --version X.Y.Z
 *   node scripts/release-publish-skill.mjs wait-beta     --version X.Y.Z [--timeout-ms N]
 *
 * patch   replaces every scripts/engine-checksums.txt in the zip (one per
 *         provider copy) and package/skill/scripts/engine-checksums.txt in the
 *         npm tarball, in place.
 * sign    signs with the PKCS#8 key in SKILL_SIGNING_KEY (a release-environment
 *         secret, if Paul moves it there). Exits 3 without one: the job then
 *         stops, and the zip is signed locally from 1Password instead.
 * verify  the signature is one of ours, for this version, over these bytes;
 *         how a locally signed pair is checked before it is published.
 */

import { createHash, createPrivateKey, createPublicKey, verify as verifySig } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { readTrustedKeys, signBundle, signaturePayload } from './sign-bundle.mjs';
import { patchTgz, patchZip } from './lib/archive-patch.mjs';
import { checkProRules, resolveCliBase } from './check-pro-rules.mjs';

export const NEEDS_LOCAL_SIGNING = 3;
export const NPM_NOT_PUBLISHED = 2;
const NPM_REGISTRY = 'https://registry.npmjs.org';
const VERSION_RE = /^\d+\.\d+\.\d+$/;

/** Patches the recorded checksums into both archives in place; returns what changed. */
export function patchArchives({ zipPath, tgzPath, text }) {
  const zip = patchZip(fs.readFileSync(zipPath), (n) => /(^|\/)scripts\/engine-checksums\.txt$/.test(n), text);
  const tgz = patchTgz(fs.readFileSync(tgzPath), (n) => n === 'package/skill/scripts/engine-checksums.txt', text);
  fs.writeFileSync(zipPath, zip.zip);
  fs.writeFileSync(tgzPath, tgz.tgz);
  return { zip: zip.replaced, tgz: tgz.replaced };
}

/** The recorded checksums must list five assets for one engine version. */
export function checkRecorded(text) {
  const lines = text.split('\n').filter((l) => l.trim() && !l.startsWith('#'));
  const versions = new Set(lines.map((l) => l.split(/\s+/)[0]));
  if (lines.length !== 5 || versions.size !== 1 || !lines.every((l) => /^\S+ impeccable-\S+ [0-9a-f]{64}$/.test(l))) {
    throw new Error(`the recorded engine-checksums.txt is not five lines for one engine version:\n${text}`);
  }
  return [...versions][0];
}

export function signWithKey(zipPath, version, pem, trustedKeys = readTrustedKeys()) {
  const key = createPrivateKey(pem);
  const envelope = signBundle(fs.readFileSync(zipPath), version, key, trustedKeys);
  const out = `${zipPath}.sig.json`;
  fs.writeFileSync(out, `${JSON.stringify(envelope, null, 2)}\n`);
  return out;
}

/** Throws unless `envelope` is a trusted signature for `version` over exactly `bytes`. */
export function verifyEnvelope(bytes, envelope, version, trustedKeys = readTrustedKeys()) {
  const fields = ['schema', 'keyId', 'version', 'artifact', 'size', 'sha256', 'signature'];
  if (!envelope || Object.keys(envelope).length !== fields.length || !fields.every((f) => Object.hasOwn(envelope, f))) {
    throw new Error('the signature file is not a bundle signature');
  }
  if (envelope.schema !== 1 || envelope.version !== version || envelope.artifact !== 'universal.zip') {
    throw new Error(`the signature is for ${envelope.artifact} ${envelope.version}, not universal.zip ${version}`);
  }
  if (envelope.size !== bytes.length || envelope.sha256 !== createHash('sha256').update(bytes).digest('hex')) {
    throw new Error('the signature covers different bytes than this run built');
  }
  const hex = Object.hasOwn(trustedKeys, envelope.keyId) ? trustedKeys[envelope.keyId] : null;
  if (typeof hex !== 'string' || !/^[0-9a-f]{64}$/.test(hex)) throw new Error(`unknown signing key ${envelope.keyId}`);
  const publicKey = createPublicKey({ key: Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), Buffer.from(hex, 'hex')]), format: 'der', type: 'spki' });
  if (!verifySig(null, signaturePayload(envelope), publicKey, Buffer.from(envelope.signature, 'hex'))) {
    throw new Error('the signature does not verify');
  }
  return envelope.keyId;
}

/** Read JSON while honoring `signal` even if a custom fetch implementation does not wire body reads to it. */
async function readJsonWithSignal(res, signal) {
  if (signal?.aborted) throw signal.reason ?? new Error('request aborted');
  if (!signal) return res.json();
  return new Promise((resolve, reject) => {
    const onAbort = () => reject(signal.reason ?? new Error('request aborted'));
    signal.addEventListener('abort', onAbort, { once: true });
    Promise.resolve()
      .then(() => res.json())
      .then(
        (val) => { signal.removeEventListener('abort', onAbort); resolve(val); },
        (err) => { signal.removeEventListener('abort', onAbort); reject(err); },
      );
  });
}

/** Creates an AbortController with a ref'd timer so Node 22 and Node 24 both honor deadlines even on synthetic streams. */
function withTimeoutSignal(ms) {
  const controller = new AbortController();
  const timer = setTimeout(() => {
    const err = new Error(`request timed out after ${ms}ms`);
    err.name = 'TimeoutError';
    controller.abort(err);
  }, Math.max(1, ms));
  return { signal: controller.signal, clear: () => clearTimeout(timer) };
}

/**
 * Checks whether impeccable@<version> is already on npm without warming the
 * 300s Cloudflare cache on /impeccable (the per-version route is dynamic).
 * Returns true on verified 200, false on 404, and throws on any other status.
 */
export async function npmVersionPublished(version, {
  registry = NPM_REGISTRY,
  fetchImpl = fetch,
  timeoutMs = 15_000,
} = {}) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const base = registry.replace(/\/$/, '');
  const url = `${base}/impeccable/${encodeURIComponent(version)}`;
  const { signal, clear } = withTimeoutSignal(timeoutMs);
  try {
    const res = await fetchImpl(url, {
      redirect: 'error',
      signal,
      headers: { accept: 'application/json', 'cache-control': 'no-cache' },
    });
    if (res.status === 404) return false;
    if (!res.ok) throw new Error(`registry probe failed for impeccable@${version}: HTTP ${res.status}`);
    const doc = await readJsonWithSignal(res, signal);
    if (doc?.name !== 'impeccable' || doc?.version !== version) {
      throw new Error(`unexpected registry payload for impeccable@${version}: got ${doc?.name}@${doc?.version}`);
    }
    return true;
  } finally {
    clear();
  }
}

/**
 * Waits for npm's beta dist-tag to name `version` while verifying `latest` did
 * not move to `version` and that the abbreviated packument carries a matching
 * `versions[version]` record. Uses a cache-busting query string so the check
 * reads fresh registry state instead of a stale 300s CDN response.
 */
export async function waitForNpmBetaTag(version, {
  registry = NPM_REGISTRY,
  fetchImpl = fetch,
  timeoutMs = 5 * 60_000,
  intervalMs = 5_000,
  requestTimeoutMs = 15_000,
  allowLatest = false,
  sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  now = Date.now,
  log = console.log,
} = {}) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const base = registry.replace(/\/$/, '');
  const deadline = now() + timeoutMs;
  let attempt = 0;
  let lastBeta = '';
  for (;;) {
    const remaining = deadline - now();
    if (attempt > 0 && remaining <= 0) {
      throw new Error(`npm's beta tag names ${lastBeta}, not ${version}`);
    }
    attempt += 1;
    const url = `${base}/impeccable?t=${now()}-${attempt}`;
    const { signal, clear } = withTimeoutSignal(Math.min(requestTimeoutMs, remaining > 0 ? remaining : 1));
    let doc = null;
    try {
      const res = await fetchImpl(url, {
        redirect: 'error',
        signal,
        headers: { accept: 'application/vnd.npm.install-v1+json', 'cache-control': 'no-cache' },
      });
      if (res.ok) {
        doc = await readJsonWithSignal(res, signal);
      } else if (res.status < 500 && res.status !== 429) {
        throw new Error(`registry returned HTTP ${res.status} for impeccable dist-tags`);
      }
    } catch (err) {
      if (/^registry returned HTTP|^unexpected registry payload|a beta release must not move it/.test(err.message)) {
        throw err;
      }
      if (now() >= deadline) throw err;
    } finally {
      clear();
    }
    if (doc !== null) {
      const tags = doc?.['dist-tags'];
      if (doc?.name !== 'impeccable' || !tags || typeof tags !== 'object' || Array.isArray(tags)) {
        throw new Error(`unexpected registry payload for impeccable dist-tags: got ${doc?.name}`);
      }
      if (typeof tags.latest !== 'string' || !VERSION_RE.test(tags.latest)) {
        throw new Error(`unexpected registry payload for impeccable dist-tags: invalid latest '${tags.latest}'`);
      }
      if (tags.beta !== undefined && typeof tags.beta !== 'string') {
        throw new Error(`unexpected registry payload for impeccable dist-tags: invalid beta '${tags.beta}'`);
      }
      const beta = tags.beta ?? '';
      const latest = tags.latest;
      lastBeta = beta;
      if (!allowLatest && latest === version) {
        throw new Error(`npm latest moved to ${version}; a beta release must not move it`);
      }
      if (beta === version) {
        const record = doc.versions && typeof doc.versions === 'object' ? doc.versions[version] : null;
        if (record && typeof record === 'object' && record.version === version) {
          if (now() > deadline) {
            throw new Error(`timed out waiting for npm beta tag ${version}`);
          }
          return { beta, latest };
        }
        log(`waiting for npm packument versions[${version}] record to appear`);
      } else {
        log(`waiting for npm beta tag to reflect ${version} (got '${beta}')`);
      }
    }
    const left = deadline - now();
    if (left <= 0) {
      throw new Error(`npm's beta tag names ${lastBeta}, not ${version}`);
    }
    await sleep(Math.min(intervalMs, left));
  }
}

/**
 * Automated post-beta smoke check: before auto-promoting to stable,
 * verify the live published beta bundle + signature, npm beta dist-tag,
 * impeccable.style beta pointer, and production Pro rules endpoint agree.
 */
export async function betaSmokeCheck(version, {
  repo = 'pbakaus/impeccable',
  registry = NPM_REGISTRY,
  siteUrl = 'https://impeccable.style/api/version',
  root,
  fetchImpl = fetch,
  trustedKeys = readTrustedKeys(),
  checkPro = (v, r) => checkProRules({ version: v, ...(r ? { root: r } : {}), base: resolveCliBase(process.env) }),
  allowLatest = false,
  timeoutMs = 30_000,
  log = console.log,
} = {}) {
  if (!VERSION_RE.test(version ?? '')) throw new Error(`invalid version: ${version}`);
  const releases = `https://github.com/${repo}/releases/download/skill-v${version}`;
  const getBuf = async (url) => {
    const { signal, clear } = withTimeoutSignal(timeoutMs);
    try {
      const res = await fetchImpl(url, { redirect: 'follow', signal, headers: { 'cache-control': 'no-cache' } });
      if (!res.ok) throw new Error(`beta smoke download failed (${url}): HTTP ${res.status}`);
      return Buffer.from(await res.arrayBuffer());
    } finally {
      clear();
    }
  };
  const [zipBytes, sigBytes] = await Promise.all([
    getBuf(`${releases}/universal.zip`),
    getBuf(`${releases}/universal.zip.sig.json`),
  ]);
  const sig = JSON.parse(sigBytes.toString('utf8'));
  const keyId = verifyEnvelope(zipBytes, sig, version, trustedKeys);
  log(`✓ beta smoke: skill-v${version}/universal.zip signature valid (${keyId}, sha256 ${sig.sha256.slice(0, 12)}…)`);

  const npmTags = await waitForNpmBetaTag(version, { registry, fetchImpl, timeoutMs, intervalMs: 2_000, allowLatest, log });
  log(`✓ beta smoke: npm impeccable@beta is ${npmTags.beta} (latest ${npmTags.latest})`);

  const { signal, clear } = withTimeoutSignal(timeoutMs);
  let siteDoc;
  try {
    const res = await fetchImpl(`${siteUrl}?t=${Date.now()}`, { redirect: 'error', signal, headers: { 'cache-control': 'no-cache' } });
    if (!res.ok) throw new Error(`beta smoke site pointer failed: HTTP ${res.status}`);
    siteDoc = await readJsonWithSignal(res, signal);
  } finally {
    clear();
  }
  if (siteDoc?.beta !== version) {
    throw new Error(`beta smoke: ${siteUrl} serves beta '${siteDoc?.beta ?? ''}', expected '${version}'`);
  }
  log(`✓ beta smoke: ${siteUrl} serves beta ${siteDoc.beta}`);

  const pro = await checkPro(version, root);
  if (!pro?.ok) throw new Error(`beta smoke: ${pro?.message || `Pro rules for ${version} not ready`}`);
  log(`✓ beta smoke: ${pro.message}`);
  return { version, sha256: sig.sha256, keyId, npm: npmTags, site: siteDoc };
}

async function main(argv) {
  const [command, ...rest] = argv;
  const value = (name) => {
    const i = rest.indexOf(name);
    return i === -1 ? undefined : rest[i + 1];
  };
  const need = (name) => value(name) ?? (() => { throw new Error(`${command} needs ${name}`); })();
  if (command === 'patch') {
    const text = fs.readFileSync(need('--checksums'), 'utf8');
    const engine = checkRecorded(text);
    const r = patchArchives({ zipPath: need('--zip'), tgzPath: need('--tgz'), text });
    console.log(`✓ engine ${engine} checksums in ${r.zip.length} bundle copies and the npm package`);
  } else if (command === 'sign') {
    const pem = process.env.SKILL_SIGNING_KEY;
    if (!pem) {
      console.error('No SKILL_SIGNING_KEY in this environment: sign universal.zip locally (node scripts/sign-bundle.mjs <version> universal.zip), attach both to a draft skill-v<version> release, and rerun this job.');
      return NEEDS_LOCAL_SIGNING;
    }
    console.log(`✓ signed ${signWithKey(need('--zip'), need('--version'), pem)}`);
  } else if (command === 'verify') {
    const keyId = verifyEnvelope(fs.readFileSync(need('--zip')), JSON.parse(fs.readFileSync(need('--sig'), 'utf8')), need('--version'));
    console.log(`✓ signed by ${keyId} over this run's universal.zip`);
  } else if (command === 'npm-published') {
    const version = need('--version');
    const published = await npmVersionPublished(version);
    if (published) {
      console.log(`impeccable@${version} is on npm`);
      return 0;
    }
    return NPM_NOT_PUBLISHED;
  } else if (command === 'wait-beta') {
    const version = need('--version');
    const timeoutRaw = value('--timeout-ms');
    const timeoutMs = timeoutRaw ? Number(timeoutRaw) : undefined;
    if (timeoutRaw !== undefined && (!Number.isFinite(timeoutMs) || timeoutMs < 0)) {
      throw new Error(`invalid --timeout-ms: ${timeoutRaw}`);
    }
    const allowLatest = rest.includes('--allow-latest');
    const { beta, latest } = await waitForNpmBetaTag(version, { allowLatest, ...(timeoutMs === undefined ? {} : { timeoutMs }) });
    console.log(`✓ npm beta tag is ${beta} (latest is ${latest})`);
  } else if (command === 'smoke') {
    const version = need('--version');
    const rootArg = value('--root');
    await betaSmokeCheck(version, {
      ...(rootArg ? { root: path.resolve(rootArg) } : {}),
      allowLatest: rest.includes('--allow-latest'),
    });
  } else {
    throw new Error('usage: release-publish-skill.mjs <patch|sign|verify|npm-published|wait-beta|smoke> …');
  }
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((code) => process.exit(code), (error) => {
    console.error(`✗ ${error.message}`);
    process.exit(1);
  });
}
