/**
 * scripts/release-publish-skill.mjs: patching the recorded checksums into the
 * built bundle and npm package, and signing then verifying a bundle with a
 * throwaway key (never the real one).
 */
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import {
  NPM_NOT_PUBLISHED,
  betaSmokeCheck,
  checkRecorded,
  npmVersionPublished,
  patchArchives,
  signWithKey,
  verifyEnvelope,
  waitForNpmBetaTag,
} from '../scripts/release-publish-skill.mjs';
import { createProviderZip } from '../scripts/lib/zip.js';
import { readZipEntry } from '../scripts/lib/archive-patch.mjs';
import { publicKeyHex, signBundle } from '../scripts/sign-bundle.mjs';

const RECORDED = [
  '# Engine binary digests',
  ...['darwin-arm64', 'darwin-x64', 'linux-x64', 'linux-arm64', 'windows-x64.exe'].map((t, i) => `4.14.0 impeccable-${t} ${String(i).repeat(64)}`),
  '',
].join('\n');

let tmp;
describe('release publish-skill steps', () => {
  before(() => { tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'release-publish-skill-')); });
  after(() => fs.rmSync(tmp, { recursive: true, force: true }));

  it('patches every bundle copy and the npm package in place', { skip: process.platform === 'win32' && 'Unix modes' }, async () => {
    const dist = path.join(tmp, 'dist');
    for (const p of ['.claude/skills/impeccable/scripts', '.agents/skills/impeccable/scripts']) {
      fs.mkdirSync(path.join(dist, 'universal', p), { recursive: true });
      fs.writeFileSync(path.join(dist, 'universal', p, 'engine-checksums.txt'), 'old\n');
    }
    await createProviderZip(path.join(dist, 'universal'), dist, 'universal');
    const pkg = path.join(tmp, 'pkg');
    fs.mkdirSync(path.join(pkg, 'skill/scripts'), { recursive: true });
    fs.writeFileSync(path.join(pkg, 'package.json'), JSON.stringify({ name: 'fixture', version: '4.14.0', files: ['skill/scripts'] }));
    fs.writeFileSync(path.join(pkg, 'skill/scripts/engine-checksums.txt'), 'old\n');
    const tgzName = execFileSync('npm', ['pack', '--silent', '--pack-destination', tmp], { cwd: pkg, encoding: 'utf8' }).trim().split('\n').pop();
    const r = patchArchives({ zipPath: path.join(dist, 'universal.zip'), tgzPath: path.join(tmp, tgzName), text: RECORDED });
    assert.equal(r.zip.length, 2);
    assert.deepEqual(r.tgz, ['package/skill/scripts/engine-checksums.txt']);
    assert.equal(readZipEntry(fs.readFileSync(path.join(dist, 'universal.zip')), '.agents/skills/impeccable/scripts/engine-checksums.txt').toString(), RECORDED);
  });

  it('accepts only five recorded lines for one engine version', () => {
    assert.equal(checkRecorded(RECORDED), '4.14.0');
    assert.throws(() => checkRecorded(RECORDED.replace(/^4\.14\.0 impeccable-linux-x64/m, '4.13.9 impeccable-linux-x64')), /five lines for one engine version/);
    assert.throws(() => checkRecorded(RECORDED.split('\n').slice(0, 4).join('\n')), /five lines/);
  });

  it('signs with a key, and verify accepts exactly those bytes for that version', () => {
    const { privateKey, publicKey } = generateKeyPairSync('ed25519');
    const keys = { 'test-only': publicKeyHex(publicKey) };
    const zip = path.join(tmp, 'universal.zip');
    fs.writeFileSync(zip, 'the bundle bytes');
    const sig = signWithKey(zip, '4.14.0', privateKey.export({ format: 'pem', type: 'pkcs8' }), keys);
    const envelope = JSON.parse(fs.readFileSync(sig, 'utf8'));
    assert.equal(verifyEnvelope(fs.readFileSync(zip), envelope, '4.14.0', keys), 'test-only');
    assert.throws(() => verifyEnvelope(Buffer.from('the bundle bytez'), envelope, '4.14.0', keys), /different bytes/);
    assert.throws(() => verifyEnvelope(fs.readFileSync(zip), envelope, '4.14.1', keys), /not universal\.zip 4\.14\.1/);
    assert.throws(() => verifyEnvelope(fs.readFileSync(zip), envelope, '4.14.0', {}), /unknown signing key/);
    assert.throws(() => verifyEnvelope(fs.readFileSync(zip), { ...envelope, signature: '0'.repeat(128) }, '4.14.0', keys), /does not verify/);
  });

  it('refuses to sign with a key that is not in the trusted keyring', () => {
    const { privateKey } = generateKeyPairSync('ed25519');
    const zip = path.join(tmp, 'other.zip');
    fs.writeFileSync(zip, 'x');
    assert.throws(() => signWithKey(zip, '4.14.0', privateKey.export({ format: 'pem', type: 'pkcs8' }), {}), /not in the trusted bundle keyring/);
  });

  it('probes impeccable@<version> on the dynamic per-version route without following redirects', async () => {
    assert.equal(NPM_NOT_PUBLISHED, 2);
    const seen = [];
    const okFetch = async (url, init) => {
      seen.push({ url, init });
      return { ok: true, status: 200, json: async () => ({ name: 'impeccable', version: '4.14.0' }) };
    };
    assert.equal(await npmVersionPublished('4.14.0', { fetchImpl: okFetch }), true);
    assert.equal(seen[0].url, 'https://registry.npmjs.org/impeccable/4.14.0');
    assert.equal(seen[0].init.redirect, 'error');

    const missFetch = async () => ({ ok: false, status: 404, json: async () => ({}) });
    assert.equal(await npmVersionPublished('4.14.0', { fetchImpl: missFetch }), false);

    const wrongFetch = async () => ({ ok: true, status: 200, json: async () => ({ name: 'other', version: '4.14.0' }) });
    await assert.rejects(() => npmVersionPublished('4.14.0', { fetchImpl: wrongFetch }), /unexpected registry payload/);

    const errFetch = async () => ({ ok: false, status: 503, json: async () => ({}) });
    await assert.rejects(() => npmVersionPublished('4.14.0', { fetchImpl: errFetch }), /HTTP 503/);
  });

  it('polls cache-busted dist-tags until beta and versions[version] match, and fails closed on bad tags or stalled responses', async () => {
    let nowMs = 1_000;
    const urls = [];
    const responses = [
      { ok: true, status: 200, json: async () => ({ name: 'impeccable', 'dist-tags': { latest: '4.13.9', beta: '4.13.9' }, versions: {} }) },
      { ok: true, status: 200, json: async () => ({ name: 'impeccable', 'dist-tags': { latest: '4.13.9', beta: '4.14.0' }, versions: {} }) },
      { ok: true, status: 200, json: async () => ({ name: 'impeccable', 'dist-tags': { latest: '4.13.9', beta: '4.14.0' }, versions: { '4.14.0': { version: '4.14.0' } } }) },
    ];
    const r = await waitForNpmBetaTag('4.14.0', {
      fetchImpl: async (url, init) => {
        urls.push(url);
        assert.equal(init.redirect, 'error');
        assert.ok(init.signal instanceof AbortSignal);
        return responses.shift();
      },
      now: () => nowMs,
      sleep: async (ms) => { nowMs += ms; },
      intervalMs: 5_000,
      timeoutMs: 30_000,
      log: () => {},
    });
    assert.deepEqual(r, { beta: '4.14.0', latest: '4.13.9' });
    assert.equal(urls.length, 3);
    assert.notEqual(urls[0], urls[1]);
    assert.match(urls[0], /^https:\/\/registry\.npmjs\.org\/impeccable\?t=/);

    await assert.rejects(
      () => waitForNpmBetaTag('4.14.0', {
        fetchImpl: async () => ({ ok: true, status: 200, json: async () => ({ name: 'impeccable', 'dist-tags': { latest: '4.14.0', beta: '4.14.0' }, versions: { '4.14.0': { version: '4.14.0' } } }) }),
        now: () => 0,
        sleep: async () => {},
        log: () => {},
      }),
      /npm latest moved to 4\.14\.0/,
    );

    await assert.rejects(
      () => waitForNpmBetaTag('4.14.0', {
        fetchImpl: async () => ({ ok: true, status: 200, json: async () => ({ name: 'impeccable', 'dist-tags': { beta: ['4.14.0'], latest: '4.13.9' }, versions: {} }) }),
        now: () => 0,
        sleep: async () => {},
        log: () => {},
      }),
      /invalid beta/,
    );

    await assert.rejects(
      () => waitForNpmBetaTag('4.14.0', {
        fetchImpl: async () => ({ ok: true, status: 200, json: async () => ({ name: 'impeccable', 'dist-tags': { beta: '4.14.0' }, versions: {} }) }),
        now: () => 0,
        sleep: async () => {},
        log: () => {},
      }),
      /invalid latest/,
    );

    // Stalled response body aborts within the remaining deadline.
    const start = Date.now();
    await assert.rejects(
      () => waitForNpmBetaTag('4.14.0', {
        fetchImpl: async (_url, init) => ({
          ok: true,
          status: 200,
          json: () => new Promise((_resolve, reject) => {
            init.signal.addEventListener('abort', () => reject(init.signal.reason), { once: true });
          }),
        }),
        timeoutMs: 40,
        intervalMs: 10,
        log: () => {},
      }),
    );
    assert.ok(Date.now() - start < 1_000, 'stalled body read should abort promptly on deadline');
  });

  it('betaSmokeCheck verifies signed zip, npm beta, site beta pointer, and Pro rules (and supports allowLatest on rerun)', async () => {
    const { privateKey, publicKey } = generateKeyPairSync('ed25519');
    const keys = { 'test-only': publicKeyHex(publicKey) };
    const zipBytes = Buffer.from('signed-bundle');
    const sig = signBundle(zipBytes, '4.14.0', privateKey, keys);
    const makeFetch = ({ npmLatest = '4.13.21', siteBeta = '4.14.0', tampered = false } = {}) => async (url) => {
      if (url.endsWith('/universal.zip')) return { ok: true, status: 200, arrayBuffer: async () => (tampered ? Buffer.from('bad') : zipBytes) };
      if (url.endsWith('/universal.zip.sig.json')) return { ok: true, status: 200, arrayBuffer: async () => Buffer.from(JSON.stringify(sig)) };
      if (url.includes('registry.npmjs.org')) {
        return { ok: true, status: 200, json: async () => ({ name: 'impeccable', 'dist-tags': { latest: npmLatest, beta: '4.14.0' }, versions: { '4.14.0': { version: '4.14.0' } } }) };
      }
      if (url.includes('/api/version')) return { ok: true, status: 200, json: async () => ({ skills: '4.13.21', beta: siteBeta }) };
      throw new Error(`unexpected ${url}`);
    };
    let seenRoot = null;
    const ok = await betaSmokeCheck('4.14.0', {
      root: '/tmp/release-src',
      fetchImpl: makeFetch(),
      trustedKeys: keys,
      checkPro: async (_v, r) => { seenRoot = r; return { ok: true, message: 'Pro rules ready' }; },
      log: () => {},
    });
    assert.equal(seenRoot, '/tmp/release-src');
    assert.equal(ok.sha256, sig.sha256);
    assert.equal(ok.keyId, 'test-only');

    // allowLatest permits reruns after latest already moved.
    const rerun = await betaSmokeCheck('4.14.0', {
      fetchImpl: makeFetch({ npmLatest: '4.14.0' }),
      trustedKeys: keys,
      allowLatest: true,
      checkPro: async () => ({ ok: true, message: 'Pro rules ready' }),
      log: () => {},
    });
    assert.equal(rerun.npm.latest, '4.14.0');

    await assert.rejects(() => betaSmokeCheck('4.14.0', { fetchImpl: makeFetch({ tampered: true }), trustedKeys: keys, checkPro: async () => ({ ok: true }), log: () => {} }), /different bytes/);
    await assert.rejects(() => betaSmokeCheck('4.14.0', { fetchImpl: makeFetch({ siteBeta: '4.13.21' }), trustedKeys: keys, checkPro: async () => ({ ok: true }), log: () => {} }), /serves beta '4\.13\.21'/);
    await assert.rejects(() => betaSmokeCheck('4.14.0', { fetchImpl: makeFetch(), trustedKeys: keys, checkPro: async () => ({ ok: false, message: 'missing Pro rules' }), log: () => {} }), /missing Pro rules/);
  });
});
