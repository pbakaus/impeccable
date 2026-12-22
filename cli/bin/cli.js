#!/usr/bin/env node
// `impeccable` npm shim: finds the platform binary and execs it with argv.
// Order: $IMPECCABLE_BIN, the @impeccable/cli-<os>-<arch> optional dependency,
// the version-pinned user cache (~/.impeccable/bin/<version>/), then a
// download into that cache from the public release channel. The cache and the
// download are verified against skill/scripts/engine-checksums.txt (shipped in
// the package); a <binary>.verified stamp holding the manifest digest and the
// binary's size records that a cached binary passed, until either changes or
// the binary is newer than the stamp.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import { createRequire } from 'node:module';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const pkg = require('../../package.json');
const OS = { darwin: 'darwin', linux: 'linux', win32: 'windows' }[process.platform] || process.platform;
const ARCH = { arm64: 'arm64', x64: 'x64' }[process.arch] || process.arch;
const TARGET = `${OS}-${ARCH}`;
const EXE = OS === 'windows' ? 'impeccable.exe' : 'impeccable';
const PLATFORM_PKG = `@impeccable/cli-${TARGET}`;
// The engine version travels as the pinned optionalDependency range.
const VERSION = String(pkg.optionalDependencies?.[PLATFORM_PKG] || Object.values(pkg.optionalDependencies || {})[0] || '').replace(/^[^\d]*/, '');
const CACHE_ROOT = process.env.IMPECCABLE_HOME || path.join(os.homedir(), '.impeccable');
const CACHED = path.join(CACHE_ROOT, 'bin', VERSION, EXE);
const BASE = (process.env.IMPECCABLE_DOWNLOAD_BASE || 'https://github.com/pbakaus/impeccable/releases/download').replace(/\/$/, '');
const ASSET = `impeccable-${TARGET}${OS === 'windows' ? '.exe' : ''}`;
const URL = `${BASE}/engine-v${VERSION}/${ASSET}`;
const MANIFEST = path.join(path.dirname(fileURLToPath(import.meta.url)), '..', '..', 'skill', 'scripts', 'engine-checksums.txt');
const STAMP = `${CACHED}.verified`;
const SELF_PATH = (() => {
  const self = fileURLToPath(import.meta.url);
  try { return fs.realpathSync(self); } catch { return self; }
})();
const MAX_SHIM_DEPTH = 3;

function isSelf(p) {
  try { return fs.realpathSync(p) === SELF_PATH; } catch { return false; }
}

function exists(p) { try { return !!p && fs.statSync(p).isFile(); } catch { return false; } }
function runnable(p) {
  if (!exists(p)) return false;
  if (OS === 'windows') return true;
  try { fs.accessSync(p, fs.constants.X_OK); return true; } catch { return false; }
}
// Extractors that preserve tarball modes (e.g. mise) can leave a platform
// binary 0644. Repair the bit in place when writable; return false on a
// read-only install tree so locate() falls back to the verified 0755 cache.
function ensureExecutable(p) {
  if (runnable(p)) return true;
  if (!exists(p) || OS === 'windows') return false;
  try {
    fs.chmodSync(p, 0o755);
    return runnable(p);
  } catch {
    return false;
  }
}
// A stamp counts only while it holds an accepted digest and the binary's size,
// and the binary has not changed since it was written.
function stampValid(accepted) {
  try {
    const [digest, size] = fs.readFileSync(STAMP, 'utf8').trim().split(/\s+/);
    const bin = fs.statSync(CACHED);
    return accepted.includes(digest) && size === String(bin.size) && bin.mtimeMs <= fs.statSync(STAMP).mtimeMs;
  } catch { return false; }
}
// The digest MANIFEST records for this version and asset, or '' when none.
function expectedDigest(wanted = ASSET) {
  try {
    for (const line of fs.readFileSync(MANIFEST, 'utf8').split(/\r?\n/)) {
      const [version, asset, sum] = line.trim().split(/\s+/);
      if (version === VERSION && asset === wanted) return (sum || '').toLowerCase();
    }
  } catch { /* no manifest: nothing verifies */ }
  return '';
}
function fromPackage() {
  try { return path.join(path.dirname(require.resolve(`${PLATFORM_PKG}/package.json`)), 'bin', EXE); } catch { return null; }
}
async function download() {
  if (!VERSION) return null;
  // Fail closed, like the skill launcher and `impeccable install`: no digest
  // on record refuses the download before any request, and nothing is written
  // until the hash matches, so a refusal leaves the cache dir untouched.
  const expected = expectedDigest();
  if (!expected) {
    throw new Error(`no checksum for engine ${VERSION} (${ASSET}) in ${MANIFEST}; refusing the unverified download`);
  }
  const res = await fetch(URL, { redirect: 'follow' });
  if (!res.ok) {
    if (res.status >= 500 && res.status < 600) {
      const host = new globalThis.URL(res.url).hostname;
      const github = host === 'github.com' || host.endsWith('.github.com')
        || host === 'githubusercontent.com' || host.endsWith('.githubusercontent.com');
      const detail = github
        ? `GitHub's downloads are failing right now (HTTP ${res.status} from ${host}). This is an outage on GitHub's side, not a problem with your setup or the CLI, so updating won't help. Check https://www.githubstatus.com and run the same command again once GitHub has recovered.`
        : `${host} is failing right now (HTTP ${res.status}), a server error on ${host}'s side. Try again later.`;
      process.stderr.write(`impeccable: could not download engine ${VERSION}: ${detail}\n`);
    }
    return null;
  }
  const buf = Buffer.from(await res.arrayBuffer());
  if (createHash('sha256').update(buf).digest('hex') !== expected) {
    throw new Error(`checksum mismatch downloading ${URL}`);
  }
  fs.mkdirSync(path.dirname(CACHED), { recursive: true });
  const tmp = `${CACHED}.part.${process.pid}`;
  try {
    fs.writeFileSync(tmp, buf, { mode: 0o755 });
    fs.renameSync(tmp, CACHED);
  } catch (err) {
    try { fs.rmSync(tmp, { force: true }); } catch { /* best effort */ }
    throw err;
  }
  try { fs.writeFileSync(STAMP, `${expected} ${buf.length}\n`); } catch { /* next run hashes again */ }
  return CACHED;
}
function isSymlink(p) {
  try { return fs.lstatSync(p).isSymbolicLink(); } catch { return false; }
}
function seedCacheFromPackage(fromPkg) {
  if (!VERSION || process.env.IMPECCABLE_NO_ENGINE_CONSOLIDATION) return;
  const expected = expectedDigest();
  if (!expected) return;
  if (exists(CACHED) && stampValid([expected])) return;
  try {
    const binDir = path.dirname(path.dirname(CACHED));
    const verDir = path.dirname(CACHED);
    if (isSymlink(CACHE_ROOT) || isSymlink(binDir) || isSymlink(verDir) || isSymlink(CACHED) || isSymlink(STAMP)) return;
    const buf = fs.readFileSync(fromPkg);
    if (createHash('sha256').update(buf).digest('hex') !== expected) return;
    fs.mkdirSync(verDir, { recursive: true });
    const tmp = `${CACHED}.part.${process.pid}`;
    try {
      fs.writeFileSync(tmp, buf, { mode: 0o755, flag: 'wx' });
      fs.renameSync(tmp, CACHED);
    } catch (err) {
      try { fs.rmSync(tmp, { force: true }); } catch { /* best effort */ }
      throw err;
    }
    const stampTmp = `${STAMP}.part.${process.pid}`;
    try {
      fs.writeFileSync(stampTmp, `${expected} ${buf.length}\n`, { mode: 0o644, flag: 'wx' });
      fs.renameSync(stampTmp, STAMP);
    } catch (err) {
      try { fs.rmSync(stampTmp, { force: true }); } catch { /* best effort */ }
    }
  } catch { /* best effort: read-only cache never breaks the CLI */ }
}
async function locate() {
  const envBin = process.env.IMPECCABLE_BIN;
  if (envBin) {
    if (!runnable(envBin)) {
      process.stderr.write(`impeccable: IMPECCABLE_BIN is set to ${envBin} but it is not executable; refusing to fall back\n`);
      process.exit(127);
    }
    if (isSelf(envBin)) {
      process.stderr.write(`impeccable: IMPECCABLE_BIN is set to ${envBin}, which resolves to this npm CLI shim rather than a native engine binary; unset IMPECCABLE_BIN or point it to a native engine binary (refusing to fall back)\n`);
      process.exit(127);
    }
    const depth = Number.parseInt(process.env.IMPECCABLE_SHIM_DEPTH || '0', 10);
    if (Number.isFinite(depth) && depth >= MAX_SHIM_DEPTH) {
      process.stderr.write(`impeccable: IMPECCABLE_BIN (${envBin}) recursed back into the npm CLI shim; unset IMPECCABLE_BIN or point it to a native engine binary (refusing to fall back)\n`);
      process.exit(127);
    }
    return envBin;
  }
  const fromPkg = fromPackage();
  if (exists(fromPkg)) {
    seedCacheFromPackage(fromPkg);
    if (ensureExecutable(fromPkg)) return fromPkg;
  }
  if (exists(CACHED)) {
    // Windows on ARM runs x64 binaries, and the launchers fall back to that asset.
    const accepted = [expectedDigest(), TARGET === 'windows-arm64' && expectedDigest('impeccable-windows-x64.exe')].filter(Boolean);
    if (stampValid(accepted) && ensureExecutable(CACHED)) return CACHED;
    let digest = '';
    try { digest = createHash('sha256').update(fs.readFileSync(CACHED)).digest('hex'); } catch { /* unreadable: unverified */ }
    if (digest && accepted.includes(digest) && ensureExecutable(CACHED)) {
      try { fs.writeFileSync(STAMP, `${digest} ${fs.statSync(CACHED).size}\n`); } catch { /* read-only cache: verified this run */ }
      return CACHED;
    }
    process.stderr.write(`impeccable: cannot verify the cached engine ${CACHED} against ${MANIFEST}; downloading engine ${VERSION} again\n`);
  }
  return download().catch((err) => { process.stderr.write(`impeccable: ${err.message}\n`); return null; });
}

// `--version` / `-v` is answered by the shim itself, without a binary: this
// package's version, then the engine it pins, the line the engine prints too
// (docs/CLI-CONTRACT.md).
const argv = process.argv.slice(2);
if (argv[0] === '--version' || argv[0] === '-v') {
  process.stdout.write(`impeccable ${pkg.version} (engine ${VERSION})\n`);
  process.exit(0);
}

const bin = await locate();
if (!bin) {
  process.stderr.write(
    `impeccable: no binary for ${TARGET}. Install ${PLATFORM_PKG}@${VERSION}, set IMPECCABLE_BIN, `
    + `or download impeccable-${TARGET} v${VERSION} from ${BASE} into ${CACHED}.\n`,
  );
  process.exit(127);
}
// How the binary spells itself in the commands it prints: always
// `npx impeccable@latest`, the engine's own fallback too. Never a version:
// promotion moves `latest` to this same tarball, so a pinned version would
// outlive its release. Plain `npx impeccable` can run an older copy that a
// project installed or npx cached.
const SELF = 'npx impeccable@latest';
const childEnv = { IMPECCABLE_SELF: SELF, ...process.env, IMPECCABLE_CLI_VERSION: pkg.version };
if (process.env.IMPECCABLE_BIN) {
  const depth = Number.parseInt(process.env.IMPECCABLE_SHIM_DEPTH || '0', 10);
  childEnv.IMPECCABLE_SHIM_DEPTH = String((Number.isFinite(depth) && depth > 0 ? depth : 0) + 1);
}
if (exists(MANIFEST) && !childEnv.IMPECCABLE_ENGINE_MANIFEST) {
  childEnv.IMPECCABLE_ENGINE_MANIFEST = MANIFEST;
}
const result = spawnSync(bin, argv, {
  stdio: 'inherit',
  env: childEnv,
});
if (result.error) {
  process.stderr.write(`impeccable: failed to run ${bin}: ${result.error.message}\n`);
  process.exit(127);
}
process.exit(result.status === null ? 1 : result.status);
