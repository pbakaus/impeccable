/**
 * The npm shim's download path (`cli/bin/cli.js`).
 *
 * The shim is the last resort in the binary lookup, and it caches what it
 * fetches, so it has to fail closed the same way the skill launcher
 * (`skill/scripts/impeccable`) and `impeccable install`
 * (`crates/skills/src/engine_binary.rs`) do: the digest comes from
 * `skill/scripts/engine-checksums.txt`, never from the release server. No line
 * for the version and asset refuses before any request, a payload that
 * disagrees refuses after the fetch, and both leave nothing in the cache dir.
 * A cached binary is hashed against the same line and then trusted through
 * its `.verified` stamp, but only while the stamp holds that digest and the
 * binary's size and is not older than the binary; a cached binary that fails
 * the hash is downloaded again.
 *
 * Two things keep these cases honest about which lookup arm they exercise.
 * First, the shim runs from a staged copy (`<tmp>/cli/bin/cli.js` beside a
 * copy of the repo's package.json) with no node_modules anywhere under it, so
 * `require.resolve('@impeccable/cli-<os>-<arch>')` fails the way it does on a
 * machine without the optional dependency. Those platform packages are a
 * release prerequisite, so a test run from the repo would otherwise start
 * resolving them and pass without ever reaching the download. Second, the
 * fixture server records every request, and each download case asserts the
 * asset was actually fetched, so a future lookup shortcut fails loudly instead
 * of going green on an untested path. The last case installs a fake platform
 * package next to the staged shim and pins the precedence the other cases
 * depend on being absent.
 */
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { after, before, beforeEach, describe, it } from 'node:test';

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const PKG_PATH = path.join(REPO, 'package.json');
const VERSION = JSON.parse(fs.readFileSync(PKG_PATH, 'utf8'))
  .optionalDependencies['@impeccable/cli-darwin-arm64'];
const TARGET = `${{ darwin: 'darwin', linux: 'linux', win32: 'windows' }[process.platform] || process.platform}`
  + `-${{ arm64: 'arm64', x64: 'x64' }[process.arch] || process.arch}`;
const PLATFORM_PKG = `@impeccable/cli-${TARGET}`;
const ASSET = `impeccable-${TARGET}${process.platform === 'win32' ? '.exe' : ''}`;
const ASSET_PATH = `/engine-v${VERSION}/${ASSET}`;

// A stand-in engine binary: a script that prints its argv so a successful
// download is observable end to end.
const PAYLOAD = Buffer.from('#!/bin/sh\necho "fake-engine $*"\n');
const DIGEST = createHash('sha256').update(PAYLOAD).digest('hex');

/** Every path the server was asked for since the last test started. */
let requests = [];
let server;
let base;
let responseStatus = 200;
/** Per-path `{ status, body }` answers for cases that serve more than one asset. */
let routes = new Map();

before(async () => {
  server = http.createServer((req, res) => {
    requests.push(req.url);
    const route = routes.get(req.url);
    if (route) {
      res.writeHead(route.status ?? 200);
      res.end(route.body ?? '');
      return;
    }
    if (req.url === ASSET_PATH) {
      if (responseStatus !== 200) { res.writeHead(responseStatus); res.end(); return; }
      res.writeHead(200, { 'content-type': 'application/octet-stream' });
      res.end(PAYLOAD);
      return;
    }
    res.writeHead(404);
    res.end('');
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  base = `http://127.0.0.1:${server.address().port}`;
});

after(() => new Promise((resolve) => server.close(resolve)));

beforeEach(() => { requests = []; responseStatus = 200; routes = new Map(); });

/**
 * A throwaway copy of the shim at `<tmp>/cli/bin/cli.js`, with the repo's
 * package.json where the shim reads it from (`../../package.json`), a manifest
 * holding `line` at `<tmp>/skill/scripts/engine-checksums.txt` (the path the
 * published package ships it at), and no node_modules on the lookup path
 * above it.
 */
function stageShim(line = `${VERSION} ${ASSET} ${DIGEST}`) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-shim-'));
  fs.mkdirSync(path.join(dir, 'cli', 'bin'), { recursive: true });
  fs.mkdirSync(path.join(dir, 'skill', 'scripts'), { recursive: true });
  fs.writeFileSync(path.join(dir, 'skill', 'scripts', 'engine-checksums.txt'), `# test manifest\n\n${line}\n`);
  fs.copyFileSync(PKG_PATH, path.join(dir, 'package.json'));
  fs.copyFileSync(path.join(REPO, 'cli', 'bin', 'cli.js'), path.join(dir, 'cli', 'bin', 'cli.js'));
  return { dir, shim: path.join(dir, 'cli', 'bin', 'cli.js') };
}

/**
 * Run a staged shim and collect its output. Async on purpose: the fixture
 * server lives in this process, so a synchronous spawn would block the event
 * loop and the child's fetch would never be answered.
 */
function run(shim, args, env) {
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [shim, ...args], { env });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (d) => { stdout += d; });
    child.stderr.on('data', (d) => { stderr += d; });
    child.on('close', (status) => resolve({ status, stdout, stderr }));
  });
}

/**
 * Stage a shim and run it with its own cache dir, optionally pre-filled with a
 * binary that is unstamped, or stamped with `stamp` and aged `stampAge` ms.
 * `nodeOptions` and `exe` let a case pose as another platform.
 */
async function runShim(args = ['engine-probe'], { line, cached, stamp, stampAge = 0, exe = 'impeccable', nodeOptions } = {}) {
  const { dir, shim } = stageShim(line);
  if (cached) {
    const bin = path.join(dir, 'bin', VERSION, exe);
    fs.mkdirSync(path.dirname(bin), { recursive: true });
    fs.writeFileSync(bin, cached, { mode: 0o755 });
    if (stamp !== undefined) {
      fs.writeFileSync(`${bin}.verified`, stamp);
      if (stampAge) {
        const past = new Date(Date.now() - stampAge);
        fs.utimesSync(`${bin}.verified`, past, past);
      }
    }
  }
  const env = { ...process.env, IMPECCABLE_HOME: dir, IMPECCABLE_DOWNLOAD_BASE: base };
  delete env.IMPECCABLE_BIN;
  if (nodeOptions) env.NODE_OPTIONS = nodeOptions;
  return { ...(await run(shim, args, env)), home: dir };
}

/** Everything under the cache dir, so a refusal can be shown to leave no trace. */
function cacheEntries(home) {
  const root = path.join(home, 'bin');
  if (!fs.existsSync(root)) return [];
  const out = [];
  const walk = (dir) => {
    for (const name of fs.readdirSync(dir)) {
      const p = path.join(dir, name);
      if (fs.statSync(p).isDirectory()) walk(p);
      else out.push(path.relative(root, p));
    }
  };
  walk(root);
  return out;
}

describe('npm shim download verification', { skip: process.platform === 'win32' ? 'posix only' : false }, () => {
  const cachedEntries = [path.join(VERSION, 'impeccable'), path.join(VERSION, 'impeccable.verified')];

  it('attributes GitHub storage outages to GitHub', async () => {
    const mock = "globalThis.fetch = async () => ({ ok: false, status: 504, url: 'https://release-assets.githubusercontent.com/asset' });";
    const res = await runShim([], { nodeOptions: `--import=data:text/javascript,${encodeURIComponent(mock)}` });
    assert.equal(res.status, 127);
    assert.equal(res.stderr.split('\n')[0], `impeccable: could not download engine ${VERSION}: GitHub's downloads are failing right now (HTTP 504 from release-assets.githubusercontent.com). This is an outage on GitHub's side, not a problem with your setup or the CLI, so updating won't help. Check https://www.githubstatus.com and run the same command again once GitHub has recovered.`);
  });

  it('attributes a 503 to the download host', async () => {
    responseStatus = 503;
    const res = await runShim();
    assert.equal(res.status, 127);
    assert.ok(res.stderr.includes("impeccable: could not download engine " + VERSION + ": 127.0.0.1 is failing right now (HTTP 503), a server error on 127.0.0.1's side. Try again later.\n"), res.stderr);
    assert.match(res.stderr, /no binary for/);
    assert.deepEqual(requests, [ASSET_PATH]);
    assert.deepEqual(cacheEntries(res.home), []);
  });

  it('caches and runs a download whose hash matches the manifest, and stamps it', async () => {
    const res = await runShim(['hello']);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /fake-engine hello/);
    assert.deepEqual(requests, [ASSET_PATH]);
    assert.deepEqual(cacheEntries(res.home), cachedEntries);
  });

  it('refuses before any request when the manifest has no line for the version', async () => {
    const res = await runShim(['hello'], { line: `0.0.0-other ${ASSET} ${DIGEST}` });
    assert.equal(res.status, 127);
    assert.match(res.stderr, /no checksum for engine /);
    assert.match(res.stderr, /refusing the unverified download/);
    assert.deepEqual(requests, []);
    assert.deepEqual(cacheEntries(res.home), []);
  });

  it('refuses when the downloaded bytes do not match the manifest digest', async () => {
    const res = await runShim(['hello'], { line: `${VERSION} ${ASSET} ${'0'.repeat(64)}` });
    assert.equal(res.status, 127);
    assert.match(res.stderr, /checksum mismatch downloading/);
    assert.deepEqual(requests, [ASSET_PATH]);
    assert.deepEqual(cacheEntries(res.home), []);
  });

  it('hashes an unstamped cached binary once, stamps it and never downloads', async () => {
    const res = await runShim(['hi'], { cached: PAYLOAD });
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /fake-engine hi/);
    assert.deepEqual(requests, []);
    assert.deepEqual(cacheEntries(res.home), cachedEntries);
  });

  it('downloads again when an unstamped cached binary does not match the manifest', async () => {
    const res = await runShim(['hi'], { cached: Buffer.from('#!/bin/sh\necho "tampered $*"\n') });
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stderr, /cannot verify the cached engine/);
    assert.match(res.stdout, /fake-engine hi/);
    assert.deepEqual(requests, [ASSET_PATH]);
    assert.deepEqual(cacheEntries(res.home), cachedEntries);
    assert.deepEqual(fs.readFileSync(path.join(res.home, 'bin', VERSION, 'impeccable')), PAYLOAD);
  });

  for (const [what, stamp] of [['is empty', ''], ['holds another digest', `${'0'.repeat(64)} ${PAYLOAD.length}`], ['predates the size field', DIGEST]]) {
    it(`rehashes a cached binary whose stamp ${what}, rewrites it and never downloads`, async () => {
      const res = await runShim(['hi'], { cached: PAYLOAD, stamp });
      assert.equal(res.status, 0, res.stderr);
      assert.match(res.stdout, /fake-engine hi/);
      assert.deepEqual(requests, []);
      assert.deepEqual(cacheEntries(res.home), cachedEntries);
      assert.equal(fs.readFileSync(path.join(res.home, 'bin', VERSION, 'impeccable.verified'), 'utf8').trim(), `${DIGEST} ${PAYLOAD.length}`);
    });
  }

  const tampered = Buffer.from('#!/bin/sh\necho "tampered $*"\n');
  for (const [how, stamp, stampAge] of [
    ['written after its stamp', `${DIGEST} ${tampered.length}\n`, 60000],
    ['moved in with an older mtime', `${DIGEST} ${PAYLOAD.length}\n`, 0],
  ]) {
    it(`downloads again when a cached binary was ${how}`, async () => {
      const res = await runShim(['hi'], { cached: tampered, stamp, stampAge });
      assert.equal(res.status, 0, res.stderr);
      assert.match(res.stderr, /cannot verify the cached engine/);
      assert.match(res.stdout, /fake-engine hi/);
      assert.deepEqual(requests, [ASSET_PATH]);
      assert.deepEqual(cacheEntries(res.home), cachedEntries);
      assert.deepEqual(fs.readFileSync(path.join(res.home, 'bin', VERSION, 'impeccable')), PAYLOAD);
    });
  }

  it('runs a cached binary on a good stamp without hashing it', async () => {
    const digest = '1'.repeat(64);
    const res = await runShim(['hi'], { line: `${VERSION} ${ASSET} ${digest}`, cached: PAYLOAD, stamp: `${digest} ${PAYLOAD.length}\n` });
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /fake-engine hi/);
    assert.equal(res.stderr, '');
    assert.deepEqual(requests, []);
  });

  it('accepts the x64 digest for a cached engine on Windows on ARM, like the launchers', async () => {
    const posing = "Object.defineProperty(process,'platform',{value:'win32'});Object.defineProperty(process,'arch',{value:'arm64'});";
    const res = await runShim(['hi'], {
      line: `${VERSION} impeccable-windows-x64.exe ${DIGEST}`,
      cached: PAYLOAD,
      exe: 'impeccable.exe',
      nodeOptions: `--import=data:text/javascript,${encodeURIComponent(posing)}`,
    });
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /fake-engine hi/);
    assert.deepEqual(requests, []);
    assert.equal(fs.readFileSync(path.join(res.home, 'bin', VERSION, 'impeccable.exe.verified'), 'utf8').trim(), `${DIGEST} ${PAYLOAD.length}`);
  });

  const onWindowsArm = `--import=data:text/javascript,${encodeURIComponent("Object.defineProperty(process,'platform',{value:'win32'});Object.defineProperty(process,'arch',{value:'arm64'});")}`;
  const ARM_ASSET = 'impeccable-windows-arm64.exe';
  const X64_ASSET = 'impeccable-windows-x64.exe';
  const ARM_PATH = `/engine-v${VERSION}/${ARM_ASSET}`;
  const X64_PATH = `/engine-v${VERSION}/${X64_ASSET}`;
  const runArm = (line, options) => runShim(['hi'], { line, exe: 'impeccable.exe', nodeOptions: onWindowsArm, ...options });
  const exeEntries = [path.join(VERSION, 'impeccable.exe'), path.join(VERSION, 'impeccable.exe.verified')];
  // Distinct bytes, so a digest checked or stamped for the wrong asset shows.
  const X64_PAYLOAD = Buffer.from('#!/bin/sh\necho "x64-fake-engine $*"\n');
  const X64_DIGEST = createHash('sha256').update(X64_PAYLOAD).digest('hex');
  const X64_STAMP = `${X64_DIGEST} ${X64_PAYLOAD.length}`;
  const readStamp = (home) => fs.readFileSync(path.join(home, 'bin', VERSION, 'impeccable.exe.verified'), 'utf8').trim();
  const WRONG = Buffer.from('#!/bin/sh\necho "tampered"\n');

  it('downloads the x64 engine on Windows on ARM when the manifest has no arm64 line', async () => {
    routes.set(X64_PATH, { body: X64_PAYLOAD });
    const res = await runArm(`${VERSION} ${X64_ASSET} ${X64_DIGEST}`);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /x64-fake-engine hi/);
    assert.deepEqual(requests, [X64_PATH], 'no arm64 request without an arm64 line');
    assert.deepEqual(cacheEntries(res.home), exeEntries);
    assert.equal(readStamp(res.home), X64_STAMP);
    const again = await run(path.join(res.home, 'cli', 'bin', 'cli.js'), ['again'], {
      ...process.env, IMPECCABLE_HOME: res.home, IMPECCABLE_DOWNLOAD_BASE: base, IMPECCABLE_BIN: '', NODE_OPTIONS: onWindowsArm,
    });
    assert.equal(again.status, 0, again.stderr);
    assert.match(again.stdout, /x64-fake-engine again/);
    assert.deepEqual(requests, [X64_PATH], 'the cached x64 engine is reused');
  });

  const bothLines = `${VERSION} ${ARM_ASSET} ${DIGEST}\n${VERSION} ${X64_ASSET} ${X64_DIGEST}`;

  it('prefers the native arm64 engine when the manifest has both', async () => {
    routes.set(ARM_PATH, { body: PAYLOAD });
    routes.set(X64_PATH, { body: PAYLOAD });
    const res = await runArm(bothLines);
    assert.equal(res.status, 0, res.stderr);
    assert.deepEqual(requests, [ARM_PATH]);
  });

  for (const status of [404, 503]) {
    it(`falls back to x64 when the arm64 asset answers ${status}`, async () => {
      routes.set(ARM_PATH, { status });
      routes.set(X64_PATH, { body: X64_PAYLOAD });
      const res = await runArm(bothLines);
      assert.equal(res.status, 0, res.stderr);
      assert.match(res.stdout, /x64-fake-engine hi/);
      assert.equal(readStamp(res.home), X64_STAMP);
      assert.equal(res.stderr, '', 'a recovered download says nothing');
      assert.deepEqual(requests, [ARM_PATH, X64_PATH]);
    });
  }

  it('does not fall back when the arm64 bytes fail verification', async () => {
    routes.set(ARM_PATH, { body: WRONG });
    routes.set(X64_PATH, { body: PAYLOAD });
    const res = await runArm(bothLines);
    assert.equal(res.status, 127);
    assert.match(res.stderr, /checksum mismatch downloading .*windows-arm64/);
    assert.deepEqual(requests, [ARM_PATH]);
    assert.deepEqual(cacheEntries(res.home), []);
  });

  it('refuses x64 bytes that fail verification on Windows on ARM', async () => {
    routes.set(X64_PATH, { body: WRONG });
    const res = await runArm(`${VERSION} ${X64_ASSET} ${X64_DIGEST}`);
    assert.equal(res.status, 127);
    assert.match(res.stderr, /checksum mismatch downloading .*windows-x64/);
    assert.deepEqual(cacheEntries(res.home), []);
  });

  it('reports one outage when neither Windows asset can be fetched', async () => {
    routes.set(ARM_PATH, { status: 503 });
    routes.set(X64_PATH, { status: 503 });
    const res = await runArm(bothLines);
    assert.equal(res.status, 127);
    assert.equal(res.stderr.match(/could not download engine/g)?.length, 1, res.stderr);
    assert.deepEqual(requests, [ARM_PATH, X64_PATH]);
    assert.deepEqual(cacheEntries(res.home), []);
  });

  it('answers --version and -v from its own package.json without touching a binary', async () => {
    const expected = `impeccable ${JSON.parse(fs.readFileSync(PKG_PATH, 'utf-8')).version} (engine ${VERSION})`;
    for (const args of [['--version'], ['-v'], ['--version', 'extra']]) {
      const flag = args.join(' ');
      const res = await runShim(args);
      assert.equal(res.status, 0, `${flag} exits 0`);
      assert.equal(res.stdout, `${expected}\n`);
      assert.deepEqual(requests, [], 'no download was attempted');
    }
  });

  it('names itself npx impeccable@latest, never a version, on the beta tag or not', async () => {
    for (const publishConfig of [{ tag: 'beta' }, undefined]) {
      const { dir, shim } = stageShim();
      const pkgFile = path.join(dir, 'package.json');
      const pkg = JSON.parse(fs.readFileSync(pkgFile, 'utf8'));
      delete pkg.publishConfig;
      if (publishConfig) pkg.publishConfig = publishConfig;
      fs.writeFileSync(pkgFile, JSON.stringify(pkg));
      const bin = path.join(dir, 'echo-self');
      fs.writeFileSync(bin, '#!/bin/sh\necho "self=$IMPECCABLE_SELF"\n', { mode: 0o755 });
      const env = { ...process.env, IMPECCABLE_HOME: dir, IMPECCABLE_DOWNLOAD_BASE: base, IMPECCABLE_BIN: bin };
      delete env.IMPECCABLE_SELF;
      const res = await run(shim, ['x'], env);
      assert.equal(res.status, 0, res.stderr);
      assert.equal(res.stdout.trim(), 'self=npx impeccable@latest');
    }
  });

  it('prefers IMPECCABLE_BIN and never downloads', async () => {
    const { dir, shim } = stageShim();
    const bin = path.join(dir, 'preinstalled');
    fs.writeFileSync(bin, '#!/bin/sh\necho "preinstalled $*"\n', { mode: 0o755 });
    const res = await run(shim, ['hi'], {
      ...process.env, IMPECCABLE_HOME: dir, IMPECCABLE_DOWNLOAD_BASE: base, IMPECCABLE_BIN: bin,
    });
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /preinstalled hi/);
    assert.deepEqual(requests, []);
    assert.deepEqual(cacheEntries(dir), []);
  });

  it('fails closed when IMPECCABLE_BIN is set but missing or not executable', async () => {
    const { dir, shim } = stageShim();
    const pkgDir = path.join(dir, 'node_modules', PLATFORM_PKG);
    fs.mkdirSync(path.join(pkgDir, 'bin'), { recursive: true });
    fs.writeFileSync(
      path.join(pkgDir, 'package.json'),
      `${JSON.stringify({ name: PLATFORM_PKG, version: VERSION }, null, 2)}\n`,
    );
    fs.writeFileSync(
      path.join(pkgDir, 'bin', 'impeccable'),
      '#!/bin/sh\necho "fallback-platform-ran"\n',
      { mode: 0o755 },
    );
    const nonExec = path.join(dir, 'not-executable');
    fs.writeFileSync(nonExec, '#!/bin/sh\necho nope\n', { mode: 0o644 });
    for (const bad of [path.join(dir, 'missing-bin'), nonExec]) {
      const res = await run(shim, ['hi'], {
        ...process.env, IMPECCABLE_HOME: dir, IMPECCABLE_DOWNLOAD_BASE: base, IMPECCABLE_BIN: bad,
      });
      assert.equal(res.status, 127, `${bad}: ${res.stderr}`);
      assert.equal(res.stdout, '', `${bad}: must not fall back to platform package`);
      assert.match(res.stderr, /IMPECCABLE_BIN.*refusing to fall back/);
      assert.deepEqual(requests, [], 'no download attempted');
    }
  });

  it('fails closed without recursing when IMPECCABLE_BIN points to the npm shim, a symlink to it, or a wrapper calling it', async () => {
    const { dir, shim } = stageShim();
    fs.chmodSync(shim, 0o755);
    const symlinkBin = path.join(dir, 'impeccable-link');
    fs.symlinkSync(shim, symlinkBin);
    const wrapperBin = path.join(dir, 'impeccable-wrapper');
    fs.writeFileSync(wrapperBin, `#!/bin/sh\nexec "${process.execPath}" "${shim}" "$@"\n`, { mode: 0o755 });

    const runBounded = (args, env, timeoutMs = 5000) => new Promise((resolve, reject) => {
      const child = spawn(process.execPath, [shim, ...args], { env, detached: true });
      let stdout = '';
      let stderr = '';
      let timedOut = false;
      const timer = setTimeout(() => {
        timedOut = true;
        try { process.kill(-child.pid, 'SIGKILL'); } catch {
          try { child.kill('SIGKILL'); } catch { /* already gone */ }
        }
      }, timeoutMs);
      child.stdout.on('data', (d) => { stdout += d; });
      child.stderr.on('data', (d) => { stderr += d; });
      child.on('error', (err) => { clearTimeout(timer); reject(err); });
      child.on('close', (status, signal) => {
        clearTimeout(timer);
        resolve({ status, signal, timedOut, stdout, stderr });
      });
    });

    for (const target of [shim, symlinkBin, wrapperBin]) {
      const env = {
        ...process.env,
        IMPECCABLE_HOME: dir,
        IMPECCABLE_DOWNLOAD_BASE: base,
        IMPECCABLE_BIN: target,
      };
      delete env.IMPECCABLE_SHIM_DEPTH;
      const res = await runBounded(['engine-probe'], env);
      assert.equal(res.timedOut, false, `${target}: recursion test hit deadline (process group killed)`);
      assert.equal(res.signal, null, `${target}: exited via signal ${res.signal}`);
      assert.equal(res.status, 127, `${target}: ${res.stderr}`);
      assert.equal(res.stdout, '', `${target}: must not fall back`);
      assert.match(res.stderr, /IMPECCABLE_BIN.*npm CLI shim.*refusing to fall back/, `${target}: ${res.stderr}`);
      assert.deepEqual(requests, [], 'no download attempted');
    }
  });

  // The precedence the download cases above depend on being absent: with the
  // optional dependency installed, the shim never reaches the cache or the
  // download. Those packages ship with every engine release, so a shim run
  // from a tree that has them takes this arm instead.
  it('prefers an installed platform package and never downloads', async () => {
    const { dir, shim } = stageShim();
    const pkgDir = path.join(dir, 'node_modules', PLATFORM_PKG);
    fs.mkdirSync(path.join(pkgDir, 'bin'), { recursive: true });
    fs.writeFileSync(
      path.join(pkgDir, 'package.json'),
      `${JSON.stringify({ name: PLATFORM_PKG, version: VERSION }, null, 2)}\n`,
    );
    fs.writeFileSync(
      path.join(pkgDir, 'bin', 'impeccable'),
      '#!/bin/sh\necho "from-platform-package $*"\n',
      { mode: 0o755 },
    );
    const env = { ...process.env, IMPECCABLE_HOME: dir, IMPECCABLE_DOWNLOAD_BASE: base };
    delete env.IMPECCABLE_BIN;
    const res = await run(shim, ['hi'], env);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /from-platform-package hi/);
    assert.deepEqual(requests, []);
    assert.deepEqual(cacheEntries(dir), []);
  });

  it('seeds the verified user cache from a platform package whose digest matches the manifest', async () => {
    const { dir, shim } = stageShim();
    const pkgDir = path.join(dir, 'node_modules', PLATFORM_PKG);
    fs.mkdirSync(path.join(pkgDir, 'bin'), { recursive: true });
    fs.writeFileSync(
      path.join(pkgDir, 'package.json'),
      `${JSON.stringify({ name: PLATFORM_PKG, version: VERSION }, null, 2)}\n`,
    );
    fs.writeFileSync(path.join(pkgDir, 'bin', 'impeccable'), PAYLOAD, { mode: 0o755 });
    const env = { ...process.env, IMPECCABLE_HOME: dir, IMPECCABLE_DOWNLOAD_BASE: base };
    delete env.IMPECCABLE_BIN;
    const res = await run(shim, ['hi'], env);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /fake-engine hi/);
    assert.deepEqual(requests, []);
    const cached = path.join(dir, 'bin', VERSION, 'impeccable');
    assert.deepEqual(fs.readFileSync(cached), PAYLOAD);
    assert.equal(fs.readFileSync(`${cached}.verified`, 'utf8'), `${DIGEST} ${PAYLOAD.length}\n`);
  });

  it('repairs a non-executable 0644 platform package binary in place without downloading', async () => {
    const { dir, shim } = stageShim();
    const pkgDir = path.join(dir, 'node_modules', PLATFORM_PKG);
    fs.mkdirSync(path.join(pkgDir, 'bin'), { recursive: true });
    fs.writeFileSync(
      path.join(pkgDir, 'package.json'),
      `${JSON.stringify({ name: PLATFORM_PKG, version: VERSION }, null, 2)}\n`,
    );
    const binPath = path.join(pkgDir, 'bin', 'impeccable');
    fs.writeFileSync(binPath, '#!/bin/sh\necho "repaired-platform-package $*"\n', { mode: 0o644 });
    const env = { ...process.env, IMPECCABLE_HOME: dir, IMPECCABLE_DOWNLOAD_BASE: base };
    delete env.IMPECCABLE_BIN;
    const res = await run(shim, ['hi'], env);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /repaired-platform-package hi/);
    assert.equal(fs.statSync(binPath).mode & 0o111, 0o111, 'platform binary repaired to executable');
    assert.deepEqual(requests, []);
  });

  it('falls back to the verified 0755 user cache when a 0644 platform binary cannot be chmodded', async () => {
    const { dir, shim } = stageShim();
    const pkgDir = path.join(dir, 'node_modules', PLATFORM_PKG);
    fs.mkdirSync(path.join(pkgDir, 'bin'), { recursive: true });
    fs.writeFileSync(
      path.join(pkgDir, 'package.json'),
      `${JSON.stringify({ name: PLATFORM_PKG, version: VERSION }, null, 2)}\n`,
    );
    const binPath = path.join(pkgDir, 'bin', 'impeccable');
    fs.writeFileSync(binPath, PAYLOAD, { mode: 0o644 });
    const mock = "import fs from 'node:fs'; fs.chmodSync = () => { const e = new Error('EROFS'); e.code = 'EROFS'; throw e; };";
    const env = {
      ...process.env,
      IMPECCABLE_HOME: dir,
      IMPECCABLE_DOWNLOAD_BASE: base,
      NODE_OPTIONS: `--import=data:text/javascript,${encodeURIComponent(mock)}`,
    };
    delete env.IMPECCABLE_BIN;
    const res = await run(shim, ['hi'], env);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /fake-engine hi/);
    assert.deepEqual(requests, [], 'cache seeded from package without network');
    assert.equal(fs.statSync(path.join(dir, 'bin', VERSION, 'impeccable')).mode & 0o111, 0o111);
  });
});
