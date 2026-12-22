#!/usr/bin/env node
/**
 * The release workflow's publish-engine steps (REN-2842), runnable and
 * testable on their own. release.yml's approval-gated `publish` job calls them
 * in order; nothing here runs outside that job. The old path
 * (release-engine.yml, publish-platform-packages.mjs) is untouched: this
 * reuses its pure helpers.
 *
 *   node scripts/release-publish-engine.mjs layout  --artifacts <dir> --out <dir>
 *   node scripts/release-publish-engine.mjs reuse   --engine X.Y.Z --out <dir>
 *   node scripts/release-publish-engine.mjs npm     --engine X.Y.Z --assets <dir> [--dry-run]
 *   node scripts/release-publish-engine.mjs checksums --engine X.Y.Z
 *
 * layout  lays the run's binaries out as release assets with .sha256 sidecars,
 *         as release-engine.yml does (impeccable-<os>-<arch>[.exe]).
 * reuse   a rerun after the engine release exists: downloads its published
 *         assets into --out and verifies each against its sidecar, so the run
 *         goes on with the bits users already have and never re-signs or
 *         rebuilds (Rust builds and Windows signatures are not reproducible).
 * checksums records engine-checksums.txt from the published release, then
 *         checks the release, the npm packages and the file agree. It calls
 *         check-engine-release.mjs's exports: that script's own entry-point
 *         check compares a file:// URL with argv[1], which never matches on
 *         Windows, so running it there would exit 0 having done nothing.
 * npm     publishes the five @impeccable/cli-<os>-<arch>@<engine> packages
 *         from those assets with npm trusted publishing (OIDC, provenance; no
 *         npm login). A version already on the registry is skipped.
 */

import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ENGINE_TARGETS, assetName, assetUrl, binaryName, download } from './fetch-engine.mjs';
import { isPublished, packPackage, packageName, stagePackage } from './publish-platform-packages.mjs';
import { checkEngineRelease, recordEngineChecksums } from './check-engine-release.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

export const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');

/** The sidecar line release-engine.yml writes: `sha256sum`'s "<hex>  <name>". */
export const sidecar = (bytes, name) => `${sha256(bytes)}  ${name}\n`;

/**
 * The run's artifacts (impeccable-<target>/<binary>, the Windows one already
 * signed) laid out as release assets plus sidecars. Every target is required.
 */
export function layout(artifactsDir, outDir) {
  fs.mkdirSync(outDir, { recursive: true });
  const written = [];
  for (const target of ENGINE_TARGETS) {
    const dir = path.join(artifactsDir, `impeccable-${target}`);
    const file = path.join(dir, binaryName(target));
    if (!fs.existsSync(file)) throw new Error(`missing ${path.relative(artifactsDir, file)}: every target is published together`);
    const bytes = fs.readFileSync(file);
    const name = assetName(target);
    fs.writeFileSync(path.join(outDir, name), bytes);
    fs.writeFileSync(path.join(outDir, `${name}.sha256`), sidecar(bytes, name));
    written.push(name);
  }
  return written;
}

/** Each asset in `dir` matches its sidecar; returns { name: sha256 }. */
export function verifyAssets(dir) {
  const digests = {};
  for (const target of ENGINE_TARGETS) {
    const name = assetName(target);
    const bytes = fs.readFileSync(path.join(dir, name));
    const recorded = fs.readFileSync(path.join(dir, `${name}.sha256`), 'utf8').trim().split(/\s+/)[0];
    const actual = sha256(bytes);
    if (recorded !== actual) throw new Error(`${name} does not match its .sha256 (${actual} vs ${recorded})`);
    digests[name] = actual;
  }
  return digests;
}

/** A rerun: the published engine release's assets, verified, in `outDir`. */
export async function reuse(engine, outDir, { fetchBytes = download } = {}) {
  fs.mkdirSync(outDir, { recursive: true });
  for (const target of ENGINE_TARGETS) {
    const name = assetName(target);
    const url = assetUrl(engine, target);
    fs.writeFileSync(path.join(outDir, name), Buffer.from(await fetchBytes(url)));
    fs.writeFileSync(path.join(outDir, `${name}.sha256`), Buffer.from(await fetchBytes(`${url}.sha256`)));
  }
  return verifyAssets(outDir);
}

/**
 * Publish the platform packages from verified assets. `pack(dir, { target })`
 * builds a .tgz with Unix 0755 on non-Windows binaries; `publish(tgzPath)`
 * runs `npm publish` on it; `published(target)` asks the registry. Returns
 * [{ target, status }] with status published | skipped | dry-run.
 */
export async function publishPlatformPackages(engine, assetsDir, {
  dryRun = false,
  published = (target) => isPublished(target, engine),
  pack = packPackage,
  publish = npmPublish,
  root = ROOT,
} = {}) {
  verifyAssets(assetsDir);
  const license = fs.readFileSync(path.join(root, 'LICENSE'));
  const outDir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-release-packages-'));
  const results = [];
  try {
    for (const target of ENGINE_TARGETS) {
      if (await published(target)) {
        results.push({ target, status: 'skipped' });
        continue;
      }
      const template = JSON.parse(fs.readFileSync(path.join(root, 'cli', 'platform-packages', target, 'package.json'), 'utf8'));
      const binary = fs.readFileSync(path.join(assetsDir, assetName(target)));
      const dir = stagePackage({ target, version: engine, binary, template, license, outDir });
      const tgzPath = pack(dir, { target });
      if (dryRun) {
        results.push({ target, status: 'dry-run' });
        continue;
      }
      publish(tgzPath);
      results.push({ target, status: 'published' });
    }
  } finally {
    fs.rmSync(outDir, { recursive: true, force: true });
  }
  return results;
}

/**
 * npm trusted publishing: the job's OIDC token authenticates, so there is no
 * `npm whoami` and no token; --provenance records the workflow that built it.
 * The platform packages are pinned by exact version, so their dist-tag is
 * never read and stays npm's default.
 */
function npmPublish(tgzPath) {
  const r = spawnSync('npm', ['publish', path.basename(tgzPath), '--access', 'public', '--provenance'], {
    cwd: path.dirname(tgzPath),
    stdio: 'inherit',
    shell: process.platform === 'win32',
  });
  if (r.status !== 0) throw new Error(`npm publish failed for ${tgzPath} (exit ${r.status})`);
}

/**
 * Record engine-checksums.txt and verify the release, checksums, and npm
 * platform packages agree. Immediately after `npm publish`, the registry can
 * take a few minutes to index newly published versions; poll while only npm
 * packages are missing until `timeoutMs` elapses. Any non-npm mismatch fails
 * immediately.
 */
export async function recordAndVerifyChecksums(version, {
  root = ROOT,
  timeoutMs = 5 * 60_000,
  intervalMs = 10_000,
  record = recordEngineChecksums,
  check = checkEngineRelease,
  sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  now = Date.now,
  log = console.log,
} = {}) {
  await record({ version, root });
  const deadline = now() + timeoutMs;
  for (;;) {
    const result = await check({ version, root });
    if (result.ok) return result;
    const onlyNpm = result.missing.length > 0 && result.missing.every((m) => m.kind === 'npm');
    if (!onlyNpm || now() >= deadline) {
      throw new Error(`engine ${version} is incomplete after publishing: ${result.missing.map((m) => m.what).join('; ')}`);
    }
    log(`waiting for npm to index ${result.missing.map((m) => m.what).join(', ')}`);
    await sleep(intervalMs);
  }
}

async function main(argv) {
  const [command, ...rest] = argv;
  const value = (name) => {
    const i = rest.indexOf(name);
    return i === -1 ? undefined : rest[i + 1];
  };
  const need = (name) => {
    const v = value(name);
    if (!v) throw new Error(`${command} needs ${name}`);
    return v;
  };
  if (command === 'layout') {
    for (const name of layout(need('--artifacts'), need('--out'))) console.log(`✓ ${name}`);
  } else if (command === 'reuse') {
    const digests = await reuse(need('--engine'), need('--out'));
    for (const [name, digest] of Object.entries(digests)) console.log(`✓ ${name} ${digest} (published)`);
  } else if (command === 'npm') {
    const engine = need('--engine');
    for (const r of await publishPlatformPackages(engine, need('--assets'), { dryRun: rest.includes('--dry-run') })) {
      console.log(`✓ ${packageName(r.target)}@${engine}: ${r.status}`);
    }
  } else if (command === 'checksums') {
    const version = need('--engine');
    const root = value('--root') ? path.resolve(value('--root')) : ROOT;
    await recordAndVerifyChecksums(version, { root });
    console.log(`✓ engine ${version}: release, npm packages and engine-checksums.txt agree`);
  } else {
    throw new Error('usage: release-publish-engine.mjs <layout|reuse|npm|checksums> …');
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`✗ ${error.message}`);
    process.exit(1);
  });
}
