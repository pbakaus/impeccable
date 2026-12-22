/**
 * scripts/release-publish-engine.mjs on fixtures: asset layout and sidecars,
 * verification, the rerun path that reuses published assets, and platform
 * package publishing with a fake registry and a fake `npm publish`.
 */
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { layout, verifyAssets, reuse, publishPlatformPackages, recordAndVerifyChecksums, sha256, sidecar } from '../scripts/release-publish-engine.mjs';
import { ENGINE_TARGETS, assetName, assetUrl, binaryName } from '../scripts/fetch-engine.mjs';
import { tgzEntries } from '../scripts/lib/archive-patch.mjs';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
let tmp;

/** The run's artifact folders, one fake binary per target. */
function artifacts(dir, skip) {
  for (const target of ENGINE_TARGETS) {
    if (target === skip) continue;
    fs.mkdirSync(path.join(dir, `impeccable-${target}`), { recursive: true });
    fs.writeFileSync(path.join(dir, `impeccable-${target}`, binaryName(target)), `binary for ${target}`);
  }
  return dir;
}

describe('release publish-engine steps', () => {
  before(() => { tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'release-publish-engine-')); });
  after(() => fs.rmSync(tmp, { recursive: true, force: true }));

  it('layout writes every asset with a sha256sum-style sidecar', () => {
    const out = path.join(tmp, 'out');
    const names = layout(artifacts(path.join(tmp, 'a')), out);
    assert.deepEqual(names, ENGINE_TARGETS.map(assetName));
    const win = assetName('windows-x64');
    assert.equal(win, 'impeccable-windows-x64.exe');
    assert.equal(fs.readFileSync(path.join(out, `${win}.sha256`), 'utf8'), `${sha256('binary for windows-x64')}  ${win}\n`);
    assert.equal(Object.keys(verifyAssets(out)).length, 5);
  });

  it('layout refuses when a target is missing, so the five publish together', () => {
    assert.throws(() => layout(artifacts(path.join(tmp, 'b'), 'linux-arm64'), path.join(tmp, 'out-b')), /missing impeccable-linux-arm64/);
  });

  it('verifyAssets refuses an asset that does not match its sidecar', () => {
    const out = path.join(tmp, 'out-c');
    layout(artifacts(path.join(tmp, 'c')), out);
    fs.writeFileSync(path.join(out, assetName('darwin-x64')), 'tampered');
    assert.throws(() => verifyAssets(out), /impeccable-darwin-x64 does not match its \.sha256/);
  });

  it('reuse downloads the published assets and verifies them', async () => {
    const served = new Map();
    for (const target of ENGINE_TARGETS) {
      const url = assetUrl('9.9.9', target);
      served.set(url, Buffer.from(`published ${target}`));
      served.set(`${url}.sha256`, Buffer.from(sidecar(`published ${target}`, assetName(target))));
    }
    const fetchBytes = async (url) => {
      if (!served.has(url)) throw new Error(`404 ${url}`);
      return served.get(url);
    };
    const digests = await reuse('9.9.9', path.join(tmp, 'reuse'), { fetchBytes });
    assert.equal(digests[assetName('linux-x64')], sha256('published linux-x64'));
    // A published asset that no longer matches its sidecar stops the rerun.
    served.set(assetUrl('9.9.9', 'linux-x64'), Buffer.from('swapped'));
    await assert.rejects(reuse('9.9.9', path.join(tmp, 'reuse-bad'), { fetchBytes }), /does not match its \.sha256/);
  });

  it('publishes each missing platform package once as a packed .tgz with 0755 on Unix binaries', async () => {
    const out = path.join(tmp, 'out-d');
    layout(artifacts(path.join(tmp, 'd')), out);
    const staged = [];
    const results = await publishPlatformPackages('9.9.9', out, {
      root: REPO,
      published: async (target) => target === 'darwin-arm64',
      publish: (tgzPath) => {
        assert.ok(tgzPath.endsWith('.tgz'), `expected packed .tgz path, got ${tgzPath}`);
        const dir = path.dirname(tgzPath);
        const pkg = JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8'));
        const bin = fs.readdirSync(path.join(dir, 'bin'))[0];
        const entries = Object.fromEntries(tgzEntries(fs.readFileSync(tgzPath)).map((e) => [e.name, e]));
        const binEntry = entries[`package/bin/${bin}`];
        assert.ok(binEntry, `${pkg.name}: tarball contains package/bin/${bin}`);
        if (!pkg.name.endsWith('-windows-x64')) {
          assert.equal(binEntry.mode & 0o777, 0o755, `${pkg.name}: Unix binary mode must be 0755`);
        }
        staged.push([pkg.name, pkg.version, fs.readFileSync(path.join(dir, 'bin', bin), 'utf8')]);
      },
    });
    assert.deepEqual(results.map((r) => r.status), ['skipped', 'published', 'published', 'published', 'published']);
    assert.deepEqual(staged.find(([name]) => name === '@impeccable/cli-windows-x64'), ['@impeccable/cli-windows-x64', '9.9.9', 'binary for windows-x64']);
    assert.equal(staged.length, 4);
  });

  it('a dry run stages but never publishes, and unverified assets are refused before anything', async () => {
    const out = path.join(tmp, 'out-e');
    layout(artifacts(path.join(tmp, 'e')), out);
    let calls = 0;
    const dry = await publishPlatformPackages('9.9.9', out, { root: REPO, dryRun: true, published: async () => false, publish: () => { calls++; } });
    assert.deepEqual(dry.map((r) => r.status), Array(5).fill('dry-run'));
    assert.equal(calls, 0);
    fs.writeFileSync(path.join(out, assetName('linux-x64')), 'tampered');
    await assert.rejects(publishPlatformPackages('9.9.9', out, { root: REPO, published: async () => false, publish: () => { calls++; } }), /does not match/);
    assert.equal(calls, 0);
  });

  it('recordAndVerifyChecksums polls while only npm packages are indexing and fails immediately on non-npm mismatches', async () => {
    let clock = 0;
    let recorded = 0;
    let checks = 0;
    const sleeps = [];
    const res = await recordAndVerifyChecksums('9.9.9', {
      root: REPO,
      timeoutMs: 60_000,
      intervalMs: 10_000,
      now: () => clock,
      sleep: async (ms) => { sleeps.push(ms); clock += ms; },
      log: () => {},
      record: async () => { recorded++; },
      check: async () => {
        checks++;
        if (checks < 3) {
          return { ok: false, missing: [{ kind: 'npm', target: 'linux-x64', what: '@impeccable/cli-linux-x64@9.9.9' }] };
        }
        return { ok: true, missing: [] };
      },
    });
    assert.equal(res.ok, true);
    assert.equal(recorded, 1);
    assert.equal(checks, 3);
    assert.deepEqual(sleeps, [10_000, 10_000]);

    // A non-npm mismatch (binary/checksum/manifest) fails immediately without sleeping.
    let nonNpmSleeps = 0;
    await assert.rejects(
      recordAndVerifyChecksums('9.9.9', {
        root: REPO,
        timeoutMs: 60_000,
        intervalMs: 10_000,
        now: () => 0,
        sleep: async () => { nonNpmSleeps++; },
        log: () => {},
        record: async () => {},
        check: async () => ({ ok: false, missing: [{ kind: 'binary', target: 'linux-x64', what: 'impeccable-linux-x64 binary' }] }),
      }),
      /engine 9\.9\.9 is incomplete after publishing: impeccable-linux-x64 binary/,
    );
    assert.equal(nonNpmSleeps, 0);

    // Exhausting timeoutMs fails with the still-missing npm packages.
    let t = 0;
    await assert.rejects(
      recordAndVerifyChecksums('9.9.9', {
        root: REPO,
        timeoutMs: 20_000,
        intervalMs: 10_000,
        now: () => t,
        sleep: async (ms) => { t += ms; },
        log: () => {},
        record: async () => {},
        check: async () => ({ ok: false, missing: [{ kind: 'npm', target: 'windows-x64', what: '@impeccable/cli-windows-x64@9.9.9' }] }),
      }),
      /@impeccable\/cli-windows-x64@9\.9\.9/,
    );
    assert.equal(t, 20_000);
  });
});
