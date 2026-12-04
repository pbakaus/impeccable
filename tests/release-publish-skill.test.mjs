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
import { checkRecorded, patchArchives, signWithKey, verifyEnvelope } from '../scripts/release-publish-skill.mjs';
import { createProviderZip } from '../scripts/lib/zip.js';
import { readZipEntry } from '../scripts/lib/archive-patch.mjs';
import { publicKeyHex } from '../scripts/sign-bundle.mjs';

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
});
