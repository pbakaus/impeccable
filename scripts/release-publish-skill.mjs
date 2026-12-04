#!/usr/bin/env node
/**
 * The release workflow's publish-skill steps (REN-2842). The skill bundle and
 * the npm package must carry the engine checksums, which exist only once the
 * engine is published, inside the approval-gated job on Windows. build-skill
 * built both archives on Linux; these steps patch the recorded checksums into
 * them in place (scripts/lib/archive-patch.mjs), so every other byte, mode
 * and line ending stays as built, then sign.
 *
 *   node scripts/release-publish-skill.mjs patch  --checksums <file> --zip <universal.zip> --tgz <impeccable-X.tgz>
 *   node scripts/release-publish-skill.mjs sign   --version X.Y.Z --zip <universal.zip>
 *   node scripts/release-publish-skill.mjs verify --version X.Y.Z --zip <universal.zip> --sig <universal.zip.sig.json>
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

export const NEEDS_LOCAL_SIGNING = 3;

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
  } else {
    throw new Error('usage: release-publish-skill.mjs <patch|sign|verify> …');
  }
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then((code) => process.exit(code), (error) => {
    console.error(`✗ ${error.message}`);
    process.exit(1);
  });
}
