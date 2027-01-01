import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const WINDOWS = process.platform === 'win32';
const COMSPEC = process.env.ComSpec || process.env.COMSPEC || 'C:\\Windows\\System32\\cmd.exe';
// Use the host's command interpreter as a harmless Windows executable. No
// downloaded release binary is executed, and all network traffic is loopback.
const PAYLOAD = WINDOWS ? fs.readFileSync(COMSPEC) : Buffer.from('#!/bin/sh\necho verified-engine\n');
const HASH = createHash('sha256').update(PAYLOAD).digest('hex');
const BIN = WINDOWS ? 'impeccable.exe' : 'impeccable';
// REN-5503: the cmd launcher pasted curl's effective URL into command lines,
// so a redirect target could run commands. Each of these would leave MARKER
// in the working directory if any part of it ran.
const MARKER = 'pwned.txt';
const INJECT = `&echo,pwned>${MARKER}&rem,`;
// A redirect target curl follows as written: a quote that closes the string
// the URL was pasted into, then the other characters cmd acts on. Userinfo is
// the part of the authority where curl accepts them.
const HOSTILE_USER = `u${INJECT}"^!comspec!%comspec%`;
const HOSTILE_PATH = `")do,echo,pwned>${MARKER}${INJECT}("%comspec%!comspec!^;=`;
// The release asset this host's launcher asks for (the cmd tests pin AMD64).
const ASSET = `impeccable-${WINDOWS ? 'windows' : process.platform === 'darwin' ? 'darwin' : 'linux'}-${!WINDOWS && process.arch === 'arm64' ? 'arm64' : 'x64'}${WINDOWS ? '.exe' : ''}`;

async function exercise(t, scenario, planted = [], reported = '', extraEnv = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const scripts = path.join(root, 'skill scripts');
  const home = path.join(root, 'home');
  const cache = path.join(root, 'cache');
  fs.mkdirSync(scripts);
  fs.mkdirSync(home);
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  const name = WINDOWS ? 'impeccable.cmd' : 'impeccable';
  const launcher = path.join(scripts, name);
  fs.copyFileSync(path.join(ROOT, 'skill/scripts', name), launcher);
  // The launchers verify against the manifest next to them, never the server.
  const digest = scenario === 'mismatch' ? '0'.repeat(64) : scenario === 'cached-stamp-trusted' ? '1'.repeat(64) : HASH;
  if (scenario !== 'no-manifest') {
    const entry = scenario === 'no-manifest-line' ? `9.9.9 ${ASSET} ${digest}` : `0.0.0-test ${ASSET} ${digest}`;
    // A CRLF checkout whose last line has no newline must still match.
    const manifest = scenario === 'crlf-manifest' ? `# test manifest\r\n\r\n${entry}` : `# test manifest\n\n${entry}\n`;
    fs.writeFileSync(path.join(scripts, 'engine-checksums.txt'), manifest);
  }
  const cacheDir = path.join(cache, 'bin', '0.0.0-test');
  if (scenario.startsWith('cached-')) {
    // A cache from an earlier run: no .verified stamp unless the scenario adds one.
    fs.mkdirSync(cacheDir, { recursive: true });
    const tampered = Buffer.from('#!/bin/sh\necho tampered-engine of another size\n');
    const cachedBin = path.join(cacheDir, BIN);
    const swapped = ['cached-tampered', 'cached-replaced', 'cached-moved-older'].includes(scenario);
    fs.writeFileSync(cachedBin, swapped ? tampered : PAYLOAD, { mode: 0o755 });
    // A stamp is trusted only while it holds the manifest digest and the
    // binary's size and is not older than the binary.
    const stamp = {
      'cached-empty-stamp': '',
      'cached-foreign-stamp': `${'0'.repeat(64)} ${PAYLOAD.length}`,
      'cached-digest-only-stamp': HASH,
      // Right digest and size, but the binary changed after the stamp.
      'cached-replaced': `${HASH} ${tampered.length}`,
      // `mv` of an older file: the mtime looks fine, only the size gives it away.
      'cached-moved-older': `${HASH} ${PAYLOAD.length}`,
      // A digest this file does not hash to, so running proves nothing rehashed.
      'cached-stamp-trusted': `${'1'.repeat(64)} ${PAYLOAD.length}\n`,
    }[scenario];
    if (stamp !== undefined) {
      fs.writeFileSync(`${cachedBin}.verified`, stamp);
      const past = new Date(Date.now() - 60000);
      if (scenario === 'cached-replaced') fs.utimesSync(`${cachedBin}.verified`, past, past);
      if (['cached-moved-older', 'cached-stamp-trusted'].includes(scenario)) fs.utimesSync(cachedBin, past, past);
    }
  }
  if (scenario === 'cache-directory-failure') {
    // A file where the cache parent belongs makes mkdir fail on every OS,
    // including privileged test runners where chmod cannot deny writes.
    fs.mkdirSync(cache);
    fs.writeFileSync(path.join(cache, 'bin'), 'blocked');
  }
  if (scenario === 'cache-write-failure') fs.mkdirSync(cacheDir, { recursive: true });
  if (scenario === 'cache-read-only') {
    // An old part the sweep cannot remove must not end the run early.
    fs.mkdirSync(cacheDir, { recursive: true });
    const stale = path.join(cacheDir, `.impeccable.part.${spawnSync(process.execPath, ['-e', '']).pid}`);
    fs.writeFileSync(stale, 'partial');
    const when = new Date(Date.now() - 3 * 24 * 3600 * 1000);
    fs.utimesSync(stale, when, when);
    fs.chmodSync(cacheDir, 0o555);
  }
  if (scenario === 'stale-staging') {
    // Leftovers from an older launcher (fixed staging names) or a killed run
    // must not block or be reused by a new download.
    fs.mkdirSync(cacheDir, { recursive: true });
    for (const name of ['impeccable.exe.part', 'impeccable.exe.sha256', '.impeccable.part.1']) {
      const stale = path.join(cacheDir, name);
      fs.writeFileSync(stale, 'stale');
      fs.chmodSync(stale, 0o444);
    }
  }
  let survivors = [];
  if (scenario === 'swept-staging') {
    // #1541: SIGKILL skips the launcher's traps, so staging leftovers pile up
    // in every version's cache until a later download sweeps them.
    const oldVersionDir = path.join(cache, 'bin', '0.0.0-old');
    const dead = () => spawnSync(process.execPath, ['-e', '']).pid;
    const stale = WINDOWS
      ? ['.impeccable.part.0912-1', '.impeccable.part.0913-2', '.impeccable.part.0914-3']
      : [`.impeccable.part.${dead()}`, `.impeccable.part.${process.pid}`, `.impeccable.part.${dead()}`];
    // Old with a dead owner, old with a live one (cmd has no PID to check, so
    // only the age decides there), recent with a dead owner.
    survivors = WINDOWS ? [stale[2]] : [stale[1], stale[2]];
    const leftovers = [[cacheDir, stale[0], true], [cacheDir, stale[1], true], [cacheDir, stale[2], false], [oldVersionDir, stale[0], true]];
    for (const [dir, name, old] of leftovers) {
      fs.mkdirSync(dir, { recursive: true });
      const leftover = path.join(dir, name);
      if (WINDOWS) {
        fs.mkdirSync(leftover);
        fs.writeFileSync(path.join(leftover, BIN), 'partial');
      } else {
        fs.writeFileSync(leftover, 'partial');
      }
      const when = new Date(Date.now() - 3 * 24 * 3600 * 1000);
      if (old) fs.utimesSync(leftover, when, when);
    }
  }
  const tools = path.join(root, 'tools');
  fs.mkdirSync(tools);
  // #1735: files in the working directory named like something the launcher
  // runs. Each leaves a marker when run; `impeccable` also passes the probe.
  for (const name of planted) {
    fs.writeFileSync(path.join(root, `${name}.cmd`),
      `@echo off\r\necho ran>"${path.join(root, `planted-${name}.txt`)}"\r\n${name === 'impeccable' ? 'echo impeccable-engine 0.0.0-test\r\n' : ''}`);
  }
  if (WINDOWS && scenario === 'shadowed-certutil') {
    // #2236: MSYS2 puts NSS's certutil ahead of System32 on PATH. It hashes
    // nothing, so the launcher must call Windows' own by its full path.
    fs.writeFileSync(path.join(tools, 'certutil.cmd'),
      `@echo off\r\necho ran>"${path.join(root, 'shadow-certutil.txt')}"\r\necho Utility to manipulate NSS certificate databases\r\nexit /b 1\r\n`);
  }
  if (!WINDOWS && scenario === 'github-outage') {
    fs.writeFileSync(path.join(tools, 'curl'), "#!/bin/sh\nprintf '%s' '504 https://release-assets.githubusercontent.com/asset'\nexit 22\n", { mode: 0o755 });
  }
  if (!WINDOWS && scenario === 'cache-write-failure') {
    // The POSIX staging name contains the launcher's PID, so intercept the
    // preceding mkdir to place a directory at precisely that file path.
    fs.writeFileSync(path.join(tools, 'mkdir'), '#!/bin/sh\n/bin/mkdir "$@" || exit $?\n/bin/mkdir "$IMPECCABLE_HOME/bin/0.0.0-test/.impeccable.part.$PPID"\n', { mode: 0o755 });
  }
  if (!WINDOWS && ['hash-failure', 'removed-during-hash'].includes(scenario)) {
    fs.writeFileSync(path.join(tools, 'shasum'),
      `#!/bin/sh\n${scenario === 'removed-during-hash' ? 'rm -f "$3"\n' : ''}printf '%s  %s\\n' '${HASH}' "$3"\nexit ${scenario === 'hash-failure' ? 1 : 0}\n`,
      { mode: 0o755 });
  }
  const placementScenarios = ['removed-before-move', 'removed-after-move', 'emptied-after-move', 'move-failure'];
  if (!WINDOWS && placementScenarios.includes(scenario)) {
    const before = scenario === 'removed-before-move' ? 'rm -f "$2"\n' : '';
    const after = scenario === 'removed-after-move' ? 'rm -f "$3"\n' : scenario === 'emptied-after-move' ? ': > "$3"\n' : '';
    fs.writeFileSync(path.join(tools, 'mv'), scenario === 'move-failure' ? '#!/bin/sh\nexit 1\n' : `#!/bin/sh\n${before}/bin/mv "$@" || exit $?\n${after}`, { mode: 0o755 });
  }
  if (WINDOWS && scenario === 'github-outage') {
    // curl.exe is an executable, so instrument only that external boundary
    // in the staged launcher, as the hash/move fault cases below do.
    const source = fs.readFileSync(launcher, 'utf8');
    assert.match(source, /^curl\.exe .*$/m);
    fs.writeFileSync(launcher, source.replace(/^curl\.exe [^\r\n]*\r?\n/gm,
      '>"%staging%\\http.txt" echo 504 https://release-assets.githubusercontent.com/asset\r\ncmd /c exit 22\r\n'));
  }
  if (scenario.startsWith('reported')) {
    // What curl reports (status, effective URL, message) is the answering
    // server's to choose. Hand the launcher that text byte for byte, including
    // characters curl itself would encode or refuse.
    const report = path.join(root, 'reported.txt');
    fs.writeFileSync(report, reported);
    if (WINDOWS) {
      const source = fs.readFileSync(launcher, 'utf8');
      assert.match(source, /^curl\.exe .*$/m);
      fs.writeFileSync(launcher, source.replace(/^curl\.exe [^\r\n]*\r?\n/gm,
        () => `copy /y "${report}" "%staging%\\http.txt" >nul\r\ncmd /c exit 22\r\n`));
    } else {
      fs.writeFileSync(path.join(tools, 'curl'), `#!/bin/sh\ncat '${report}'\nexit 22\n`, { mode: 0o755 });
    }
  }
  if (WINDOWS && scenario === 'cache-write-failure') {
    // The cmd launcher claims a fresh staging directory per run, so no
    // pre-created path can collide with it; fail the claim itself instead.
    const claim = 'mkdir "%staging%" >nul 2>nul';
    const source = fs.readFileSync(launcher, 'utf8');
    assert.equal(source.split(claim).length, 2, 'instrument exactly one claim');
    fs.writeFileSync(launcher, source.replace(claim, 'cmd /c exit 1'));
  }
  if (WINDOWS && (placementScenarios.includes(scenario) || ['hash-failure', 'removed-during-hash'].includes(scenario))) {
    // move is a cmd builtin and certutil is an .exe: PATH shims cannot
    // intercept them. Instrument ONLY the external-operation boundary in the
    // staged test copy, preserving the launcher's real labels/checks/status
    // handling. The separate valid case always runs the unmodified launcher.
    const fault = path.join(tools, 'fault.cmd');
    const hashFault = ['hash-failure', 'removed-during-hash'].includes(scenario);
    const operation = hashFault
      ? '"%SystemRoot%\\System32\\certutil.exe" -hashfile "%~1" SHA256 >"%~2" 2>nul'
      : 'move /y "%part%" "%cached%" >nul 2>nul';
    let script;
    if (hashFault) {
      script = `@echo off\n${scenario === 'removed-during-hash' ? 'del "%part%" >nul 2>nul\n' : ''}echo hash header\necho ${HASH}\nexit /b 1\n`;
    } else if (scenario === 'move-failure') {
      script = '@echo off\nexit /b 1\n';
    } else {
      const before = scenario === 'removed-before-move' ? 'del "%part%" >nul 2>nul\n' : '';
      const after = scenario === 'removed-after-move' ? 'del "%cached%" >nul 2>nul\n' : scenario === 'emptied-after-move' ? 'type nul >"%cached%"\n' : '';
      script = `@echo off\n${before}${operation}\nif errorlevel 1 exit /b 1\n${after}exit /b 0\n`;
    }
    fs.writeFileSync(fault, script.replaceAll('\n', '\r\n'));
    const source = fs.readFileSync(launcher, 'utf8');
    assert.equal(source.split(operation).length, 2, 'instrument exactly one operation');
    const replacement = `call "${fault}"${hashFault ? ' >"%~2" 2>nul' : ''}`;
    fs.writeFileSync(launcher, source.replace(operation, replacement));
  }
  const requests = [];
  const interrupt = scenario.startsWith('interrupt-') ? scenario.slice('interrupt-'.length) : null;
  let stalled;
  const stall = new Promise(resolve => { stalled = resolve; });
  let redirectTo;
  if (scenario.endsWith('redirect')) {
    const storage = http.createServer((req, res) => {
      if (scenario === 'hostile-redirect') { res.end(PAYLOAD); return; }
      res.writeHead(504); res.end();
    });
    await new Promise(resolve => storage.listen(0, '127.0.0.1', resolve));
    t.after(() => new Promise(resolve => storage.close(resolve)));
    const hostile = scenario.includes('hostile');
    redirectTo = `http://${hostile ? `${HOSTILE_USER}@` : ''}localhost:${storage.address().port}/engine${hostile ? HOSTILE_PATH : ''}`;
  }
  const server = http.createServer((req, res) => {
    requests.push(req.url);
    if (scenario === 'transport-failure') {
      req.socket.destroy();
      return;
    }
    if (interrupt) {
      // Send part of the body and never finish, so the launcher is mid-download.
      res.writeHead(200);
      res.write(PAYLOAD.subarray(0, 8), stalled);
      return;
    }
    if (scenario === 'outage-503') { res.writeHead(503); res.end(); return; }
    if (redirectTo) { res.writeHead(302, { location: redirectTo }); res.end(); return; }
    if (scenario === 'download-failure') res.writeHead(404);
    res.end(scenario === 'empty-download' ? '' : PAYLOAD);
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  t.after(() => new Promise(resolve => server.close(resolve)));
  // Keep system tools, but exclude user/npm PATH candidates and all launcher
  // overrides so the test cannot accidentally execute an installed engine.
  const env = {
    PATH: WINDOWS ? `${scenario === 'shadowed-certutil' ? `${tools};` : ''}${process.env.SystemRoot}\\System32;${process.env.SystemRoot}` : `${tools}:/usr/bin:/bin`,
    HOME: home, USERPROFILE: home, TEMP: root, TMP: root,
    IMPECCABLE_HOME: cache,
    IMPECCABLE_DOWNLOAD_BASE: `http://127.0.0.1:${server.address().port}`,
    ...extraEnv,
    ...(WINDOWS ? { SystemRoot: process.env.SystemRoot, ComSpec: COMSPEC, PROCESSOR_ARCHITECTURE: scenario === 'arm64-fallback' ? 'ARM64' : 'AMD64' } : {}),
  };
  const run = () => new Promise((resolve, reject) => {
    const child = WINDOWS
      ? spawn(COMSPEC, ['/d', ...(scenario === 'reported-delayed' ? ['/v:on'] : []), '/s', '/c', `""${launcher}" /d /c echo verified-engine"`], { env, cwd: root, windowsVerbatimArguments: true, timeout: 20000 })
      : spawn('/bin/sh', [launcher], { env, cwd: root, timeout: 20000, detached: Boolean(interrupt) });
    // Signal the whole process group, as Ctrl-C or GNU timeout would.
    if (interrupt) stall.then(() => process.kill(-child.pid, interrupt));
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', data => { stdout += data; });
    child.stderr.on('data', data => { stderr += data; });
    child.on('error', reject);
    child.on('close', (status, signal) => resolve({ status, signal, stdout, stderr }));
  });
  const result = await run();
  assert.ok(!fs.existsSync(path.join(root, MARKER)), 'text from the download server ran as a command');
  for (const name of planted) {
    assert.ok(!fs.existsSync(path.join(root, `planted-${name}.txt`)), `${name} ran from the working directory`);
  }
  if (scenario === 'cache-read-only') fs.chmodSync(cacheDir, 0o755);
  if (scenario === 'valid') {
    // The stamp is the whole check on later runs: a hash tool that always
    // fails proves nothing rehashes the cached engine.
    if (!WINDOWS) fs.writeFileSync(path.join(tools, 'shasum'), '#!/bin/sh\nexit 1\n', { mode: 0o755 });
    const requestCount = requests.length;
    const cachedResult = await run();
    assert.equal(cachedResult.status, 0, cachedResult.stderr);
    assert.match(cachedResult.stdout, /verified-engine/);
    assert.equal(cachedResult.stderr, '', 'cached execution stays quiet');
    assert.equal(requests.length, requestCount, 'subsequent runs use the cached engine without network');
  }
  assert.equal(result.signal, null, JSON.stringify(result));
  const noDownload = ['github-outage', 'reported', 'reported-delayed'].includes(scenario) || scenario.startsWith('cache-') || scenario.startsWith('no-manifest')
    || ['cached-unstamped', 'cached-empty-stamp', 'cached-foreign-stamp', 'cached-digest-only-stamp', 'cached-stamp-trusted'].includes(scenario);
  assert.equal(requests.length, noDownload ? 0 : scenario.startsWith('outage-') ? 3 : 1,
    'cache failures, a missing digest and a verified cache make no request; other scenarios download once');
  return { ...result, survivors, files: fs.existsSync(cacheDir) ? fs.readdirSync(cacheDir).sort() : [], requests, cacheDir, root };
}

// In Codex's sandbox the setup advice shrinks to who is blocking and the one command that works.
for (const [scenario, network, blocked] of [
  ['cache-directory-failure', 'on', true],
  ['cache-write-failure', 'on', true],
  ['transport-failure', 'off', true],
  ['transport-failure', 'on', false],
]) {
  test(`launcher ${blocked ? 'names' : 'does not blame'} Codex for ${scenario} with its network ${network}`, { skip: WINDOWS ? 'POSIX launcher' : false }, async t => {
    const result = await exercise(t, scenario, [], '', { CODEX_SANDBOX: 'seatbelt', ...(network === 'off' ? { CODEX_SANDBOX_NETWORK_DISABLED: '1' } : {}) });
    assert.equal(result.status, 127, JSON.stringify(result));
    assert.equal(/Codex/.test(result.stderr), blocked, result.stderr);
    if (!blocked) return;
    assert.ok(result.stderr.includes(`"${result.root}/skill scripts/impeccable" engine-probe`), result.stderr);
    assert.doesNotMatch(result.stderr, /IMPECCABLE_HOME|IMPECCABLE_BIN|curl exit/);
  });
}

for (const scenario of ['cache-directory-failure', 'cache-write-failure', 'download-failure', 'transport-failure']) {
  test(`launcher explains ${scenario} and how to retry setup`, async t => {
    const result = await exercise(t, scenario);
    assert.equal(result.status, 127, JSON.stringify(result));
    assert.doesNotMatch(result.stdout, /verified-engine/);
    assert.match(result.stderr, /engine 0\.0\.0-test/);
    assert.ok(result.stderr.includes(result.cacheDir), result.stderr);
    assert.match(result.stderr, /engine-probe/);
    assert.match(result.stderr, /IMPECCABLE_HOME/);
    assert.match(result.stderr, /IMPECCABLE_BIN/);
    if (['download-failure', 'transport-failure'].includes(scenario)) {
      assert.match(result.stderr, /could not download/);
      assert.match(result.stderr, /network/);
      // curl older than 7.75 has no %{errormsg}, so only the exit code is certain.
      assert.match(result.stderr, /\(curl exit \d+(: [^)]+)?\);/);
      assert.deepEqual(result.files, [], 'failed downloads leave no staging files');
      assert.equal(result.requests.length, 1, 'no verification without a download');
    } else {
      assert.match(result.stderr, scenario === 'cache-directory-failure' ? /cannot create/ : /cannot write/);
    }
  });
}

test('launcher downloads and runs a verified executable', async t => {
  const result = await exercise(t, 'valid');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.deepEqual(result.files, [BIN, `${BIN}.verified`], 'the binary lands with its verified stamp');
  assert.equal(result.requests.length, 1);
});

test('cmd launcher runs nothing from the working directory', { skip: WINDOWS ? false : 'Windows-only: cmd looks in the working directory before PATH' }, async t => {
  const failures = [];
  for (const name of ['impeccable', 'where', 'forfiles', 'certutil']) {
    try {
      const result = await exercise(t, 'valid', [name]);
      assert.equal(result.status, 0, result.stderr);
      assert.match(result.stdout, /verified-engine/);
    } catch (error) {
      failures.push(`${name}: ${error.message}`);
    }
  }
  assert.deepEqual(failures, []);
});

test('cmd launcher hashes with Windows certutil when another one is first on PATH', { skip: WINDOWS ? false : 'Windows-only cmd launcher' }, async t => {
  const result = await exercise(t, 'shadowed-certutil');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.ok(!fs.existsSync(path.join(result.root, 'shadow-certutil.txt')), 'the certutil on PATH ran');
});

test('launcher reads a CRLF manifest whose last line has no newline', async t => {
  const result = await exercise(t, 'crlf-manifest');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.deepEqual(result.files, [BIN, `${BIN}.verified`]);
});

test('cmd launcher on ARM64 fetches the x64 asset when only x64 has a line', { skip: WINDOWS ? false : 'Windows-only cmd launcher ARM64 fallback' }, async t => {
  const result = await exercise(t, 'arm64-fallback');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.deepEqual(result.requests, ['/engine-v0.0.0-test/impeccable-windows-x64.exe'], 'no arm64 request without an arm64 line');
  assert.deepEqual(result.files, [BIN, `${BIN}.verified`]);
});

test('launcher hashes an unstamped cached engine once, then trusts the stamp', async t => {
  const result = await exercise(t, 'cached-unstamped');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.equal(result.stderr, '');
  assert.deepEqual(result.files, [BIN, `${BIN}.verified`]);
  assert.equal(fs.readFileSync(path.join(result.cacheDir, `${BIN}.verified`), 'utf8').trim(), `${HASH} ${PAYLOAD.length}`);
});

test('launcher re-downloads a cached engine that does not match the manifest', async t => {
  const result = await exercise(t, 'cached-tampered');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stderr, /cannot verify the cached engine/);
  assert.match(result.stdout, /verified-engine/);
  assert.doesNotMatch(result.stdout, /tampered-engine/);
  assert.deepEqual(result.files, [BIN, `${BIN}.verified`]);
  assert.deepEqual(fs.readFileSync(path.join(result.cacheDir, BIN)), PAYLOAD, 'the download replaced the bad file');
});

for (const [scenario, stamp] of [['cached-empty-stamp', 'is empty'], ['cached-foreign-stamp', 'does not hold the manifest digest'], ['cached-digest-only-stamp', 'predates the size field']]) {
  test(`launcher rehashes a cached engine whose stamp ${stamp}`, async t => {
    const result = await exercise(t, scenario);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /verified-engine/);
    assert.equal(result.stderr, '');
    assert.equal(fs.readFileSync(path.join(result.cacheDir, `${BIN}.verified`), 'utf8').trim(), `${HASH} ${PAYLOAD.length}`, 'the stamp is rewritten');
  });
}

for (const [scenario, how] of [['cached-replaced', 'written after its stamp'], ['cached-moved-older', 'moved in with an older mtime']]) {
  test(`launcher re-downloads a cached engine ${how}`, async t => {
    const result = await exercise(t, scenario);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stderr, /cannot verify the cached engine/);
    assert.match(result.stdout, /verified-engine/);
    assert.doesNotMatch(result.stdout, /tampered-engine/);
    assert.deepEqual(result.files, [BIN, `${BIN}.verified`]);
    assert.deepEqual(fs.readFileSync(path.join(result.cacheDir, BIN)), PAYLOAD, 'the download replaced the swapped file');
  });
}

test('launcher runs a cached engine on a good stamp without hashing it', async t => {
  const result = await exercise(t, 'cached-stamp-trusted');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.equal(result.stderr, '');
});

test('launcher ignores stale staging files from older or killed runs', async t => {
  const result = await exercise(t, 'stale-staging');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.deepEqual(result.files.sort(),
    ['.impeccable.part.1', BIN, `${BIN}.verified`, 'impeccable.exe.part', 'impeccable.exe.sha256'].sort(),
    'the new download lands and leaves recent leftovers untouched');
});

test('launcher sweeps staging leftovers that no live download owns', async t => {
  const result = await exercise(t, 'swept-staging');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.deepEqual(result.files, [...result.survivors, BIN, `${BIN}.verified`].sort());
  assert.deepEqual(fs.readdirSync(path.join(result.cacheDir, '..', '0.0.0-old')), [], 'older versions are swept too');
});

test('sh launcher reports a read-only cache holding a stale part', { skip: WINDOWS || process.getuid?.() === 0 ? 'POSIX permissions, non-root' : false }, async t => {
  const result = await exercise(t, 'cache-read-only');
  assert.equal(result.status, 127, JSON.stringify(result));
  assert.match(result.stderr, /cannot write to cache directory/);
});

test('cmd launcher stages each run under its own name', () => {
  // Concurrent first runs used to share %cached%.part and %cached%.sha256 (#1002).
  const source = fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), 'utf8');
  assert.doesNotMatch(source, /%cached%\.(part|sha256)/);
  assert.match(source, /set "staging=[^"\n]*%RANDOM%/);
  assert.match(source, /mkdir "%staging%" >nul 2>nul\r?\nif errorlevel 1 goto claim_staging/);
});

test('cmd launcher is checked out with CRLF line endings', () => {
  const source = fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'));
  const withoutCrlf = Buffer.from(source.toString('binary').replaceAll('\r\n', ''));
  assert.equal(withoutCrlf.includes(10), false, 'cmd.exe batch labels require CRLF line endings');
});

test('sh launcher is checked out with LF line endings', () => {
  const source = fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable'));
  assert.equal(source.includes(13), false, 'sh fails on a CR in the launcher (#1462)');
});

test('cmd launcher calls PATH candidates so a batch shim returns to it', () => {
  // Without `call`, cmd.exe hands control to a .cmd candidate and never comes
  // back, so the probe and the verb it was meant to run are lost (#1240).
  const source = fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), 'utf8');
  assert.match(source, /^call "%~1" engine-probe >"%probe_tmp%" 2>nul\r?$/m);
  assert.match(source, /^call "%path_bin%" %\*\r?$/m, 'a batch shim runs under call');
  assert.doesNotMatch(source, /^"%~1" engine-probe/m);
});

test('cmd launcher runs a PATH binary directly so % in its arguments survives', () => {
  // call expands % in its arguments a second time, so `a%20b%20c` would lose
  // `%20b%`; only a .cmd or .bat candidate needs call to return.
  const source = fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), 'utf8');
  assert.match(source, /^if \/I "%path_ext%"==".cmd" goto path_shim\r?$/m);
  assert.match(source, /^if \/I "%path_ext%"==".bat" goto path_shim\r?$/m);
  assert.match(source, /^"%path_bin%" %\*\r?$/m, 'a binary runs without call');
  // npm writes an extensionless POSIX shim next to impeccable.cmd; where lists it first.
  assert.match(source, /for %%k in \(\.exe \.com \.cmd \.bat\) do if \/I "%%~xc"=="%%k"/, 'only a runnable extension is taken');
  // A FOR letter that is also a path modifier (d p n x s a t z f) makes %%~x<v> ambiguous.
  for (const [, v] of source.matchAll(/%%~[a-z$:]*?x([a-z])\b/gi)) assert.doesNotMatch(v, /[dpnxsatzf]/i, `%%~x on a loop variable whose letter is a path modifier: %%${v}`);
  assert.doesNotMatch(source, /^call impeccable %\*/m);
});

test('cmd launcher runs a .cmd engine shim found on PATH', { skip: WINDOWS ? false : 'Windows-only cmd launcher PATH probe' }, async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-shim-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const scripts = path.join(root, 'scripts');
  const tools = path.join(root, 'tools');
  const home = path.join(root, 'home');
  for (const dir of [scripts, tools, home]) fs.mkdirSync(dir);
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  const launcher = path.join(scripts, 'impeccable.cmd');
  fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), launcher);
  // npm also writes an extensionless POSIX shim; where lists it first.
  fs.writeFileSync(path.join(tools, 'impeccable'), '#!/bin/sh\nexec node "$basedir/x.js" "$@"\n');
  // An npm-style batch shim that answers the handshake, then runs the verb.
  fs.writeFileSync(path.join(tools, 'impeccable.cmd'), [
    '@echo off',
    'if "%~1"=="engine-probe" (echo impeccable-engine 0.0.0-test& exit /b 0)',
    'if defined NoDefaultCurrentDirectoryInExePath echo guard-leaked',
    'echo path-shim-ran %*',
    'exit /b 0',
    '',
  ].join('\r\n'));
  // #1735: namesakes in the working directory must lose to PATH. This
  // impeccable passes the probe and then prints nothing.
  fs.writeFileSync(path.join(root, 'impeccable.cmd'), '@echo off\r\necho impeccable-engine 0.0.0-test\r\n');
  fs.writeFileSync(path.join(root, 'findstr.cmd'), `@echo off\r\necho ran>"${path.join(root, 'planted.txt')}"\r\n`);
  const env = {
    PATH: `${tools};${process.env.SystemRoot}\\System32;${process.env.SystemRoot}`,
    HOME: home, USERPROFILE: home, TEMP: root, TMP: root,
    IMPECCABLE_HOME: path.join(root, 'cache'),
    SystemRoot: process.env.SystemRoot,
    ComSpec: COMSPEC,
    PROCESSOR_ARCHITECTURE: 'AMD64',
  };
  const result = await new Promise((resolve, reject) => {
    let stdout = '';
    let stderr = '';
    const child = spawn(COMSPEC, ['/d', '/s', '/c', `""${launcher}" detect"`], { env, cwd: root, windowsVerbatimArguments: true, timeout: 20000 });
    child.stdout.on('data', chunk => { stdout += chunk; });
    child.stderr.on('data', chunk => { stderr += chunk; });
    child.on('error', reject);
    child.on('close', (status, signal) => resolve({ status, signal, stdout, stderr }));
  });
  assert.equal(result.signal, null, JSON.stringify(result));
  assert.equal(result.status, 0, JSON.stringify(result));
  assert.match(result.stdout, /path-shim-ran detect/, 'the launcher came back from the probe and ran the verb');
  assert.ok(!fs.existsSync(path.join(root, 'planted.txt')), 'nothing ran from the working directory');
  assert.doesNotMatch(result.stdout, /guard-leaked/, 'the engine runs in the environment the launcher was given');
});

test('cmd launcher forwards engine exit code through cmd /c', { skip: WINDOWS ? false : 'Windows-only cmd /c exit-code forwarding' }, async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-exit-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const home = path.join(root, 'home');
  fs.mkdirSync(home);
  const launcher = path.join(root, 'impeccable.cmd');
  fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), launcher);
  const env = {
    PATH: `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}`,
    HOME: home, USERPROFILE: home, TEMP: root, TMP: root,
    IMPECCABLE_HOME: path.join(root, 'cache'),
    IMPECCABLE_BIN: COMSPEC,
    SystemRoot: process.env.SystemRoot,
    ComSpec: COMSPEC,
    PROCESSOR_ARCHITECTURE: 'AMD64',
  };
  const run = (args) => new Promise((resolve, reject) => {
    const child = spawn(COMSPEC, ['/d', '/s', '/c', `""${launcher}" ${args}"`], { env, cwd: root, windowsVerbatimArguments: true, timeout: 20000 });
    child.on('error', reject);
    child.on('close', (status, signal) => resolve({ status, signal }));
  });
  for (const [args, expected] of [['/c exit 2', 2], ['/c exit 1', 1], ['/c exit 0', 0]]) {
    const result = await run(args);
    assert.equal(result.signal, null, JSON.stringify(result));
    assert.equal(result.status, expected, args);
  }
});

for (const [probeStatus, trusted] of [[0, true], [1, false]]) {
  test(`sh launcher ${trusted ? 'runs' : 'skips'} a home binary whose engine-probe exits ${probeStatus}`, { skip: WINDOWS ? 'POSIX launcher probe' : false }, async t => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-probe-'));
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    const scripts = path.join(root, 'scripts');
    const home = path.join(root, 'home');
    const homeBin = path.join(home, '.impeccable', 'bin');
    fs.mkdirSync(scripts);
    fs.mkdirSync(homeBin, { recursive: true });
    fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
    fs.writeFileSync(path.join(scripts, 'engine-checksums.txt'), `0.0.0-test ${ASSET} ${HASH}\n`);
    const launcher = path.join(scripts, 'impeccable');
    fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable'), launcher);
    // Prints the handshake marker either way; only the exit status differs.
    fs.writeFileSync(path.join(homeBin, 'impeccable'),
      `#!/bin/sh\nif [ "$1" = engine-probe ]; then echo impeccable-engine 0.0.0-test; exit ${probeStatus}; fi\necho home-engine-ran\n`,
      { mode: 0o755 });
    const requests = [];
    const server = http.createServer((req, res) => {
      requests.push(req.url);
      res.writeHead(404);
      res.end();
    });
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
    t.after(() => new Promise(resolve => server.close(resolve)));
    const env = {
      PATH: '/usr/bin:/bin',
      HOME: home,
      IMPECCABLE_HOME: path.join(root, 'cache'),
      IMPECCABLE_DOWNLOAD_BASE: `http://127.0.0.1:${server.address().port}`,
    };
    const result = await new Promise((resolve, reject) => {
      const child = spawn('/bin/sh', [launcher, 'detect'], { env, cwd: root, timeout: 20000 });
      let stdout = '';
      child.stdout.on('data', data => { stdout += data; });
      child.on('error', reject);
      child.on('close', (status, signal) => resolve({ status, signal, stdout }));
    });
    assert.equal(result.signal, null, JSON.stringify(result));
    if (trusted) {
      assert.equal(result.status, 0, JSON.stringify(result));
      assert.match(result.stdout, /home-engine-ran/);
      assert.equal(requests.length, 0, 'a trusted home binary needs no download');
    } else {
      assert.equal(result.status, 127, JSON.stringify(result));
      assert.doesNotMatch(result.stdout, /home-engine-ran/);
      assert.equal(requests.length, 1, 'a failed probe falls through to the pinned download');
    }
  });
}

// The sibling engine slot is gitignored, so a skill upgrade that copies files
// over it leaves the old engine behind. POSIX: a sh stub. Windows: a copy of
// node.exe that answers `engine-probe` through engine-probe.js in the cwd.
const SIBLING_DIR = ASSET.slice('impeccable-'.length).replace(/\.exe$/, '');
// Args for a run that reaches the cached engine (a copy of cmd.exe on Windows).
const CACHED_ARGS = WINDOWS ? ['/d', '/c', 'echo verified-engine'] : ['engine-probe'];

async function runWithSibling(t, { version, probeStatus = 0, mode = 0o755, cached = false, slot = 'sibling', args = ['engine-probe'], homeOnPath = false, homePathSpelling = d => d }) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-sibling-'));
  // Windows can hold a just-run .exe open for a moment.
  t.after(() => fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  // A space and a parenthesis, as in C:\\Program Files (x86).
  const scripts = path.join(root, 'skill (scripts)');
  const home = path.join(root, 'home');
  const cache = path.join(root, 'ca (che)');
  // The stand-in engine sits in the sibling slot, or at the unversioned home path.
  const sibling = slot === 'home' ? path.join(home, '.impeccable', 'bin', BIN) : path.join(scripts, 'bin', SIBLING_DIR, BIN);
  fs.mkdirSync(path.dirname(sibling), { recursive: true });
  fs.mkdirSync(scripts, { recursive: true });
  fs.mkdirSync(home, { recursive: true });
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  // A digest the cached engine does not hash to: running it proves the stamp
  // was honored in a path with a space and a parenthesis, without a rehash.
  const digest = '1'.repeat(64);
  fs.writeFileSync(path.join(scripts, 'engine-checksums.txt'), `0.0.0-test ${ASSET} ${digest}\n`);
  const name = WINDOWS ? 'impeccable.cmd' : 'impeccable';
  const launcher = path.join(scripts, name);
  fs.copyFileSync(path.join(ROOT, 'skill/scripts', name), launcher);
  if (WINDOWS) {
    fs.copyFileSync(process.execPath, sibling);
    fs.writeFileSync(path.join(root, 'engine-probe.js'), `console.log('impeccable-engine ${version}');\nprocess.exitCode = ${probeStatus};\n`);
  } else {
    fs.writeFileSync(sibling, `#!/bin/sh\necho impeccable-engine ${version}\nexit ${probeStatus}\n`, { mode });
  }
  if (cached) {
    // A trusted cache entry: a stamp holding the manifest digest and size, newer than the binary.
    const cachedBin = path.join(cache, 'bin', '0.0.0-test', BIN);
    fs.mkdirSync(path.dirname(cachedBin), { recursive: true });
    fs.writeFileSync(cachedBin, PAYLOAD, { mode: 0o755 });
    fs.writeFileSync(`${cachedBin}.verified`, `${digest} ${PAYLOAD.length}\n`);
    const past = new Date(Date.now() - 60000);
    fs.utimesSync(cachedBin, past, past);
  }
  const requests = [];
  const server = http.createServer((req, res) => {
    requests.push(req.url);
    res.writeHead(404);
    res.end();
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  t.after(() => new Promise(resolve => server.close(resolve)));
  const env = {
    PATH: [...(homeOnPath ? [homePathSpelling(path.dirname(sibling))] : []), WINDOWS ? `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}` : '/usr/bin:/bin'].join(path.delimiter),
    HOME: home,
    IMPECCABLE_HOME: cache,
    IMPECCABLE_DOWNLOAD_BASE: `http://127.0.0.1:${server.address().port}`,
    ...(WINDOWS ? { USERPROFILE: home, TEMP: root, TMP: root, SystemRoot: process.env.SystemRoot, ComSpec: COMSPEC, PROCESSOR_ARCHITECTURE: 'AMD64' } : {}),
  };
  const result = await new Promise((resolve, reject) => {
    const child = WINDOWS
      ? spawn(COMSPEC, ['/d', '/s', '/c', `""${launcher}" ${args.join(' ')}"`], { env, cwd: root, windowsVerbatimArguments: true, timeout: 20000 })
      : spawn('/bin/sh', [launcher, ...args], { env, cwd: root, timeout: 20000 });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', data => { stdout += data; });
    child.stderr.on('data', data => { stderr += data; });
    child.on('error', reject);
    child.on('close', (status, signal) => resolve({ status, signal, stdout, stderr }));
  });
  assert.equal(result.signal, null, JSON.stringify(result));
  return { ...result, requests };
}

test('launcher runs a sibling engine that reports the pinned version', async t => {
  const result = await runWithSibling(t, { version: '0.0.0-test' });
  assert.equal(result.status, 0, JSON.stringify(result));
  assert.match(result.stdout, /impeccable-engine 0\.0\.0-test/);
  assert.equal(result.stderr, '');
  assert.deepEqual(result.requests, []);
});

test('launcher skips a home engine from another version and runs the cached one', async t => {
  const result = await runWithSibling(t, { version: '0.0.0-old', slot: 'home', cached: true, args: CACHED_ARGS });
  assert.equal(result.status, 0, JSON.stringify(result));
  assert.match(result.stdout, /verified-engine/);
  assert.doesNotMatch(result.stdout, /impeccable-engine/);
  for (const part of [path.join('.impeccable', 'bin', BIN), '0.0.0-old', '0.0.0-test']) {
    assert.ok(result.stderr.includes(part), result.stderr);
  }
  assert.deepEqual(result.requests, []);
});

// Catches (REN-2878) a home engine the launcher has just skipped for its version, run anyway through PATH because
// ~/.impeccable/bin is on PATH and the pinned cache is empty: the person reads "skipping" and gets the old engine.
test('launcher never runs a skipped home engine through PATH', async t => {
  const result = await runWithSibling(t, { version: '0.0.0-old', slot: 'home', homeOnPath: true });
  assert.doesNotMatch(result.stdout, /impeccable-engine 0\.0\.0-old/, JSON.stringify(result));
  assert.ok(result.stderr.includes('0.0.0-old'), result.stderr);
  assert.notDeepEqual(result.requests, [], 'it fetches the pinned engine instead');
});

// Catches (#1827 review) the same check missing a skipped home engine that PATH spells another way (`bin/.`).
test('launcher never runs a skipped home engine through another spelling of its folder', async t => {
  const result = await runWithSibling(t, { version: '0.0.0-old', slot: 'home', homeOnPath: true, homePathSpelling: d => path.join(d, '.') + path.sep + '.' });
  assert.doesNotMatch(result.stdout, /impeccable-engine 0\.0\.0-old/, JSON.stringify(result));
  assert.notDeepEqual(result.requests, [], 'it fetches the pinned engine instead');
});

test('launcher runs a home engine that reports the pinned version', async t => {
  const result = await runWithSibling(t, { version: '0.0.0-test', slot: 'home' });
  assert.equal(result.status, 0, JSON.stringify(result));
  assert.match(result.stdout, /impeccable-engine 0\.0\.0-test/);
  assert.equal(result.stderr, '');
  assert.deepEqual(result.requests, []);
});

test('launcher skips a sibling engine from another version and runs the cached one', async t => {
  const result = await runWithSibling(t, { version: '0.0.0-old', cached: true, args: CACHED_ARGS });
  assert.equal(result.status, 0, JSON.stringify(result));
  assert.match(result.stdout, /verified-engine/);
  assert.doesNotMatch(result.stdout, /impeccable-engine/);
  for (const part of [path.join('bin', SIBLING_DIR, BIN), '0.0.0-old', '0.0.0-test']) {
    assert.ok(result.stderr.includes(part), result.stderr);
  }
  assert.deepEqual(result.requests, []);
});

test('sh launcher skips a sibling engine whose probe fails', { skip: WINDOWS ? 'POSIX launcher sibling stub' : false }, async t => {
  const result = await runWithSibling(t, { version: '0.0.0-test', probeStatus: 1, cached: true, args: CACHED_ARGS });
  assert.equal(result.status, 0, JSON.stringify(result));
  assert.match(result.stdout, /verified-engine/);
  assert.doesNotMatch(result.stdout, /impeccable-engine/);
  assert.match(result.stderr, /reports engine unknown/);
  assert.deepEqual(result.requests, []);
});

test('sh launcher runs a current sibling engine that lost its executable bit', { skip: WINDOWS ? 'POSIX file modes' : false }, async t => {
  const result = await runWithSibling(t, { version: '0.0.0-test', mode: 0o644 });
  assert.equal(result.status, 0, JSON.stringify(result));
  assert.match(result.stdout, /impeccable-engine 0\.0\.0-test/);
  assert.equal(result.stderr, '');
  assert.deepEqual(result.requests, []);
});

for (const scenario of ['empty-download', 'no-manifest-line', 'no-manifest', 'mismatch', 'hash-failure', 'removed-during-hash', 'removed-before-move', 'removed-after-move', 'emptied-after-move', 'move-failure']) {
  test(`launcher refuses ${scenario} with an accurate diagnostic`, async t => {
    const result = await exercise(t, scenario);
    assert.equal(result.status, 127, JSON.stringify(result));
    assert.doesNotMatch(result.stdout, /verified-engine/);
    assert.deepEqual(result.files, [], 'no unverified file or sidecar left behind');
    if (scenario.startsWith('removed')) {
      assert.match(result.stderr, /download completed but the file was removed before (verification|execution)/);
      assert.match(result.stderr, /antivirus.*logs/i);
      assert.doesNotMatch(result.stderr, /checksum mismatch/);
    } else if (scenario.startsWith('emptied') || scenario === 'empty-download') {
      assert.match(result.stderr, /downloaded file is empty/);
      assert.doesNotMatch(result.stderr, /checksum mismatch/);
    } else if (scenario === 'mismatch') {
      assert.match(result.stderr, /checksum mismatch/);
    } else if (scenario === 'move-failure') {
      assert.match(result.stderr, /could not cache the verified download/);
    } else if (scenario.startsWith('no-manifest')) {
      assert.match(result.stderr, /no checksum for engine 0\.0\.0-test \(impeccable-/);
      assert.match(result.stderr, /refusing the unverified download/);
    } else {
      assert.match(result.stderr, /refusing the unverified download/);
    }
  });
}

for (const [signal, status] of [['SIGINT', 130], ['SIGTERM', 143]]) {
  test(`launcher removes its partial download when interrupted by ${signal}`, { skip: WINDOWS ? 'POSIX launcher only; the cmd launcher stages in its own directory' : false }, async t => {
    const result = await exercise(t, `interrupt-${signal}`);
    assert.equal(result.status, status, JSON.stringify(result));
    assert.deepEqual(result.files, [], 'no staging file left behind');
  });
}

for (const [scenario, host, status] of [['outage-503', '127.0.0.1', 503], ['outage-redirect', 'localhost', 504], ['outage-hostile-redirect', 'localhost', 504]]) {
  test(`launcher attributes ${scenario} to the final download host`, async t => {
    const result = await exercise(t, scenario);
    assert.equal(result.status, 127, result.stderr);
    assert.ok(result.stderr.includes(`could not download engine 0.0.0-test: ${host} is failing right now (HTTP ${status}), a server error on ${host}'s side. Try again later.`), result.stderr);
    assert.doesNotMatch(result.stderr, /setup needs|check network|engine-probe/);
    assert.deepEqual(result.files, []);
  });
}

test('launcher attributes GitHub storage outages to GitHub', async t => {
  const result = await exercise(t, 'github-outage');
  assert.equal(result.status, 127);
  // cmd echo adds a trailing space before redirection and uses CRLF.
  assert.equal(result.stderr.trimEnd(), "impeccable: could not download engine 0.0.0-test: GitHub's downloads are failing right now (HTTP 504 from release-assets.githubusercontent.com). This is an outage on GitHub's side, not a problem with your setup or the CLI, so updating won't help. Check https://www.githubstatus.com and run the same command again once GitHub has recovered.");
});

test('launcher verifies and runs a download redirected to a URL made of shell syntax', async t => {
  const result = await exercise(t, 'hostile-redirect');
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /verified-engine/);
  assert.equal(result.stderr, '');
});

for (const [what, reported, shown] of [
  ['an ampersand in the host', `504 https://x${INJECT}/asset`, `x${INJECT} is failing right now (HTTP 504)`],
  ['a quote in the host', `504 https://x"${INJECT}"/asset`, `x"${INJECT}" is failing right now (HTTP 504)`],
  ['a closed for set in the host', `504 https://x")do,echo,pwned>${MARKER}&rem,("/asset`, `x")do,echo,pwned>${MARKER}&rem,(" is failing right now (HTTP 504)`],
  ['every character cmd acts on in the host', '503 https://%comspec%!comspec!^|<>(),;=&/asset', '%comspec%!comspec!^|<>(),;=& is failing right now (HTTP 503)'],
  // Text between single quotes in a for set is a command to cmd.
  ['a quoted command in the host', `504 https://x",'echo,pwned>${MARKER}',"y/asset`, `x",'echo,pwned>${MARKER}',"y is failing right now (HTTP 504)`],
  // Only cmd takes a status by its first digit; sh wants three.
  ['shell syntax in the status', `5${INJECT} https://example.com/asset`, WINDOWS ? `example.com is failing right now (HTTP 5${INJECT})` : '(curl exit 22: '],
  ["shell syntax in curl's message", `404 https://example.com/asset "${INJECT}`, `(curl exit 22: "${INJECT})`],
  ['userinfo and a port', '503 https://user:secret@mirror.example:8443/asset', ': mirror.example is failing right now (HTTP 503)'],
  ['a bracketed IPv6 host', '503 http://[::1]:8080/asset', ': [::1] is failing right now (HTTP 503)'],
  ['userinfo before a bracketed IPv6 host', '503 http://user:secret@[::1]:8080/asset', ': [::1] is failing right now (HTTP 503)'],
]) {
  test(`launcher prints ${what} as text and runs none of it`, async t => {
    const result = await exercise(t, 'reported', [], reported);
    assert.equal(result.status, 127, JSON.stringify(result));
    assert.ok(result.stderr.includes(shown), result.stderr);
    assert.doesNotMatch(result.stderr, /secret|not recognized|was unexpected|syntax of the command/);
    assert.deepEqual(result.files, []);
  });
}

test('cmd launcher keeps reported text literal when cmd starts with delayed expansion on', { skip: WINDOWS ? false : 'Windows-only: cmd /v:on' }, async t => {
  const result = await exercise(t, 'reported-delayed', [], '503 https://%comspec%!comspec!^|<>(),;=&/asset');
  assert.equal(result.status, 127, JSON.stringify(result));
  assert.ok(result.stderr.includes('%comspec%!comspec!^|<>(),;=& is failing right now (HTTP 503)'), result.stderr);
});

test('cmd launcher never pastes what the download server reported into a command line', () => {
  const source = fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), 'utf8');
  // %var% is pasted in before cmd parses the line; for variables and !var! are not.
  assert.doesNotMatch(source, /%(http_status|download_host|host_text|host_char|curl_error|effective_url)[:%]/);
  // Nor is it put in a for set, where quoted text is a string or a command.
  assert.doesNotMatch(source, /\bin \([^)\r\n]*(%%[a-z]|!)/i);
  // Nothing reads the report before the checksum has decided: only a failed download explains itself.
  const failed = source.indexOf('\n:download_failed');
  const reads = [...source.matchAll(/in \("%staging%\\http\.txt"\)/g)];
  assert.ok(failed > 0 && reads.length > 0);
  assert.ok(reads.every(read => read.index > failed), 'http.txt is read only in :download_failed');
});

// #1237: hooks run this launcher on every edit and turn end, and on a loaded
// Windows box each process it starts before the engine costs seconds. With a
// verified cached engine it may start at most one uname and one wc.
test('sh launcher reaches a cached engine starting almost no processes', { skip: WINDOWS ? 'POSIX launcher' : false }, async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-cost-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const scripts = path.join(root, 'skill scripts');
  const cacheDir = path.join(root, 'cache', 'bin', '0.0.0-test');
  const tools = path.join(root, 'tools');
  const log = path.join(root, 'spawned.log');
  for (const dir of [scripts, cacheDir, tools, path.join(root, 'home')]) fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable'), path.join(scripts, 'impeccable'));
  // The stub reports where it runs and the skill dir it was handed.
  const engine = Buffer.from('#!/bin/sh\necho "verified-engine cwd=$PWD skill=$IMPECCABLE_SKILL_DIR"\n');
  const digest = createHash('sha256').update(engine).digest('hex');
  fs.writeFileSync(path.join(scripts, 'engine-checksums.txt'), `0.0.0-test ${ASSET} ${digest}\n`);
  const cached = path.join(cacheDir, BIN);
  fs.writeFileSync(cached, engine, { mode: 0o755 });
  fs.writeFileSync(`${cached}.verified`, `${digest} ${engine.length}\n`);
  const project = path.join(root, 'project');
  fs.mkdirSync(project);
  const past = new Date(Date.now() - 60000);
  fs.utimesSync(cached, past, past);
  // Every external tool the launcher could reach logs itself, then runs.
  for (const name of ['dirname', 'uname', 'tr', 'wc', 'cat', 'sed', 'awk', 'basename', 'shasum', 'sha256sum', 'printf']) {
    const real = ['/usr/bin', '/bin'].map(d => path.join(d, name)).find(p => fs.existsSync(p));
    if (!real) continue;
    fs.writeFileSync(path.join(tools, name), `#!/bin/sh\necho ${name} >> '${log}'\nexec '${real}' "$@"\n`, { mode: 0o755 });
  }
  const result = spawnSync('/bin/sh', [path.join(scripts, 'impeccable'), 'engine-probe'], {
    encoding: 'utf8',
    cwd: project,
    env: { PATH: tools, HOME: path.join(root, 'home'), IMPECCABLE_HOME: path.join(root, 'cache') },
  });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout.trim(), `verified-engine cwd=${fs.realpathSync(project)} skill=${root}`,
    'the engine runs in the caller\'s directory and gets the skill dir');
  const spawned = fs.existsSync(log) ? fs.readFileSync(log, 'utf8').trim().split('\n').filter(Boolean) : [];
  const count = name => spawned.filter(s => s === name).length;
  assert.deepEqual(spawned.filter(s => !['uname', 'wc'].includes(s)), [], `no other tool runs: ${spawned}`);
  assert.ok(count('uname') <= 1 && count('wc') <= 1, `at most one uname and one wc: ${spawned}`);
});

// The Windows branch reads OS and PROCESSOR_ARCHITECTURE instead of uname.
// Exercised from a POSIX shell: a uname that runs at all fails the case.
for (const [arch, manifestAsset] of [['AMD64', 'impeccable-windows-x64.exe'], ['ARM64', 'impeccable-windows-x64.exe'], ['ARM64', 'impeccable-windows-arm64.exe']]) {
  test(`sh launcher on Windows ${arch} runs the cached engine stamped for ${manifestAsset} without uname`, { skip: WINDOWS ? 'POSIX shell stand-in for Git Bash' : false }, async t => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-win-'));
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    const scripts = path.join(root, 'scripts');
    const cacheDir = path.join(root, 'cache', 'bin', '0.0.0-test');
    const tools = path.join(root, 'tools');
    for (const dir of [scripts, cacheDir, tools, path.join(root, 'home')]) fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
    fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable'), path.join(scripts, 'impeccable'));
    const engine = Buffer.from('#!/bin/sh\necho windows-engine\n');
    const digest = createHash('sha256').update(engine).digest('hex');
    fs.writeFileSync(path.join(scripts, 'engine-checksums.txt'), `0.0.0-test ${manifestAsset} ${digest}\n`);
    const cached = path.join(cacheDir, 'impeccable.exe');
    fs.writeFileSync(cached, engine, { mode: 0o755 });
    fs.writeFileSync(`${cached}.verified`, `${digest} ${engine.length}\n`);
    const past = new Date(Date.now() - 60000);
    fs.utimesSync(cached, past, past);
    fs.writeFileSync(path.join(tools, 'uname'), `#!/bin/sh\necho uname-ran >&2\nexit 1\n`, { mode: 0o755 });
    for (const name of ['wc']) {
      const real = ['/usr/bin', '/bin'].map(d => path.join(d, name)).find(p => fs.existsSync(p));
      fs.writeFileSync(path.join(tools, name), `#!/bin/sh\nexec '${real}' "$@"\n`, { mode: 0o755 });
    }
    const result = spawnSync('/bin/sh', [path.join(scripts, 'impeccable'), 'engine-probe'], {
      encoding: 'utf8',
      env: { PATH: tools, HOME: path.join(root, 'home'), IMPECCABLE_HOME: path.join(root, 'cache'), OS: 'Windows_NT', PROCESSOR_ARCHITECTURE: arch },
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout.trim(), 'windows-engine');
    assert.doesNotMatch(result.stderr, /uname-ran/);
  });
}

// An offline bundle ships only windows-x64, which Windows on ARM can run.
for (const [name, present, expected] of [
  ['runs a bundled x64 sibling', ['windows-x64'], 'windows-x64'],
  ['prefers a bundled arm64 sibling', ['windows-x64', 'windows-arm64'], 'windows-arm64'],
]) {
  test(`sh launcher on Windows ARM64 ${name}`, { skip: WINDOWS ? 'POSIX shell stand-in for Git Bash' : false }, t => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-woa-'));
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    const scripts = path.join(root, 'scripts');
    for (const target of present) {
      fs.mkdirSync(path.join(scripts, 'bin', target), { recursive: true });
      fs.writeFileSync(path.join(scripts, 'bin', target, 'impeccable.exe'),
        `#!/bin/sh\n[ "$1" = engine-probe ] && echo impeccable-engine 0.0.0-test && exit 0\necho ${target}\n`, { mode: 0o755 });
    }
    fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
    fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable'), path.join(scripts, 'impeccable'));
    const result = spawnSync('/bin/sh', [path.join(scripts, 'impeccable'), 'context'], {
      encoding: 'utf8',
      env: { PATH: process.env.PATH, HOME: root, IMPECCABLE_HOME: path.join(root, 'cache'), IMPECCABLE_DOWNLOAD_BASE: 'http://127.0.0.1:9', OS: 'Windows_NT', PROCESSOR_ARCHITECTURE: 'ARM64' },
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout.trim(), expected);
  });
}

test('cmd launcher on Windows ARM64 runs a bundled x64 sibling without downloading', { skip: WINDOWS ? false : 'Windows-only cmd.exe check' }, t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-woa-cmd-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));
  const scripts = path.join(root, 'scripts');
  const sibling = path.join(scripts, 'bin', 'windows-x64', 'impeccable.exe');
  fs.mkdirSync(path.dirname(sibling), { recursive: true });
  fs.copyFileSync(process.execPath, sibling);
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), path.join(scripts, 'impeccable.cmd'));
  fs.writeFileSync(path.join(root, 'engine-probe.js'), "console.log('impeccable-engine 0.0.0-test');\n");
  // cmd.exe replaces an inherited PROCESSOR_ARCHITECTURE with the host's, so
  // the value is set inside the shell that runs the launcher.
  fs.writeFileSync(path.join(root, 'as-arm64.cmd'), '@set "PROCESSOR_ARCHITECTURE=ARM64"\r\n@call "%~dp0scripts\\impeccable.cmd" %*\r\n');
  const result = spawnSync(COMSPEC, ['/d', '/c', 'as-arm64.cmd', 'engine-probe'], {
    cwd: root,
    encoding: 'utf8',
    timeout: 20000,
    env: {
      PATH: `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}`,
      SystemRoot: process.env.SystemRoot, ComSpec: COMSPEC, HOME: root, USERPROFILE: root, TEMP: root, TMP: root,
      IMPECCABLE_HOME: path.join(root, 'cache'), IMPECCABLE_DOWNLOAD_BASE: 'http://127.0.0.1:9',
    },
  });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stdout.trim(), 'impeccable-engine 0.0.0-test');
  assert.equal(result.stderr, '');
});

// #1462: Windows hook commands spell the launcher C:\...\scripts\impeccable,
// and Git Bash hands that backslash-only $0 to the script. On Windows this runs
// the launcher through Git's own sh; elsewhere a directory literally named
// `skill\scripts` stands in, since a backslash is an ordinary filename byte.
const GIT_SH = WINDOWS ? (() => {
  const exec = spawnSync('git', ['--exec-path'], { encoding: 'utf8' }).stdout?.trim();
  const git = exec && path.resolve(exec, '..', '..', '..');
  return git && ['usr/bin/sh.exe', 'bin/sh.exe'].map(p => path.join(git, p)).find(p => fs.existsSync(p));
})() : '/bin/sh';
for (const form of WINDOWS ? ['absolute'] : ['absolute', 'relative']) {
  test(`sh launcher finds its directory from a backslash path (${form})`, { skip: GIT_SH || process.env.CI ? false : 'no Git sh' }, t => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-bs-'));
    t.after(() => fs.rmSync(root, { recursive: true, force: true }));
    const scripts = WINDOWS ? path.join(root, 'skill scripts') : path.join(root, 'skill\\scripts');
    const sibling = path.join(scripts, 'bin', 'windows-x64', 'impeccable.exe');
    const project = path.join(root, 'project');
    fs.mkdirSync(path.dirname(sibling), { recursive: true });
    fs.mkdirSync(project);
    fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
    if (WINDOWS) {
      fs.copyFileSync(process.execPath, sibling);
      fs.writeFileSync(path.join(project, 'engine-probe.js'), "console.log('impeccable-engine 0.0.0-test');\n");
    } else {
      fs.writeFileSync(sibling, '#!/bin/sh\necho impeccable-engine 0.0.0-test\n', { mode: 0o755 });
    }
    // On POSIX the file sh opens is named `skill\scripts\impeccable`, next to the directory.
    const launcher = WINDOWS ? path.join(scripts, 'impeccable') : `${scripts}\\impeccable`;
    // A CRLF checkout (core.autocrlf) would break sh on `set -eu\r`.
    fs.writeFileSync(launcher, fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable'), 'utf8').replace(/\r\n/g, '\n'));
    const arg0 = form === 'relative' ? path.basename(launcher) : launcher;
    // On Windows, spelled as the hook command is: a double-quoted path in `sh -c`.
    const result = spawnSync(GIT_SH, WINDOWS ? ['-c', `"${launcher}" engine-probe`] : [arg0, 'engine-probe'], {
      encoding: 'utf8',
      cwd: form === 'relative' ? root : project,
      env: {
        PATH: WINDOWS ? `${path.dirname(GIT_SH)};${process.env.SystemRoot}\\System32` : '/usr/bin:/bin',
        HOME: path.join(root, 'home'),
        OS: 'Windows_NT',
        PROCESSOR_ARCHITECTURE: 'AMD64',
        ...(WINDOWS ? { SystemRoot: process.env.SystemRoot } : {}),
      },
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout.trim(), 'impeccable-engine 0.0.0-test');
  });
}

test('sh launcher fails closed when IMPECCABLE_BIN is set but not runnable (never falls back to sibling or home)', { skip: WINDOWS ? 'POSIX launcher check' : false }, t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-envbin-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const scripts = path.join(root, 'scripts');
  const home = path.join(root, 'home');
  const platDir = path.join(scripts, 'bin', `${process.platform === 'darwin' ? 'darwin' : 'linux'}-${process.arch === 'arm64' ? 'arm64' : 'x64'}`);
  const homeBinDir = path.join(home, '.impeccable', 'bin');
  fs.mkdirSync(platDir, { recursive: true });
  fs.mkdirSync(homeBinDir, { recursive: true });
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  fs.writeFileSync(path.join(platDir, 'impeccable'), '#!/bin/sh\necho fallback-sibling-ran\n', { mode: 0o755 });
  fs.writeFileSync(path.join(homeBinDir, 'impeccable'), '#!/bin/sh\necho fallback-home-ran\n', { mode: 0o755 });
  const launcher = path.join(scripts, 'impeccable');
  fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable'), launcher);
  fs.chmodSync(launcher, 0o755);

  const nonExec = path.join(root, 'not-executable');
  fs.writeFileSync(nonExec, '#!/bin/sh\necho should-not-run\n', { mode: 0o644 });
  const missing = path.join(root, 'missing-bin');
  const dirPath = path.join(root, 'a-dir');
  fs.mkdirSync(dirPath);

  for (const bad of [missing, nonExec, dirPath]) {
    const result = spawnSync('/bin/sh', [launcher, 'version'], {
      encoding: 'utf8',
      env: { PATH: '/usr/bin:/bin', HOME: home, IMPECCABLE_BIN: bad },
    });
    assert.equal(result.status, 127, `${bad}: ${JSON.stringify(result)}`);
    assert.equal(result.stdout, '', `${bad}: fallback must not run`);
    assert.match(result.stderr, /IMPECCABLE_BIN.*refusing to fall back/, `${bad}: ${result.stderr}`);
  }
});

test('sh launcher fails closed without looping when IMPECCABLE_BIN points to itself or the npm CLI shim', { skip: WINDOWS ? 'POSIX launcher check' : false }, t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-envbin-loop-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const scripts = path.join(root, 'scripts');
  const home = path.join(root, 'home');
  fs.mkdirSync(scripts, { recursive: true });
  fs.mkdirSync(home, { recursive: true });
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  const launcher = path.join(scripts, 'impeccable');
  fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable'), launcher);
  fs.chmodSync(launcher, 0o755);

  const symlinkLauncher = path.join(root, 'launcher-link');
  fs.symlinkSync(launcher, symlinkLauncher);

  // Staged npm shim (the exact IMPECCABLE_BIN=$(command -v impeccable) case).
  fs.mkdirSync(path.join(root, 'cli', 'bin'), { recursive: true });
  fs.copyFileSync(path.join(ROOT, 'package.json'), path.join(root, 'package.json'));
  const shim = path.join(root, 'cli', 'bin', 'cli.js');
  fs.copyFileSync(path.join(ROOT, 'cli/bin/cli.js'), shim);
  fs.chmodSync(shim, 0o755);
  const shimLink = path.join(root, 'impeccable-npm-bin');
  fs.symlinkSync(shim, shimLink);

  for (const [target, pattern] of [
    [launcher, /IMPECCABLE_BIN.*recursed back into this skill launcher.*refusing to fall back/],
    [symlinkLauncher, /IMPECCABLE_BIN.*recursed back into this skill launcher.*refusing to fall back/],
    [shimLink, /IMPECCABLE_BIN.*npm CLI shim.*refusing to fall back/],
  ]) {
    const result = spawnSync('/bin/sh', [launcher, 'engine-probe'], {
      encoding: 'utf8',
      timeout: 5000,
      env: {
        PATH: `${path.dirname(process.execPath)}:/usr/bin:/bin`,
        HOME: home,
        IMPECCABLE_BIN: target,
      },
    });
    assert.equal(result.signal, null, `${target}: must exit cleanly instead of timing out`);
    assert.equal(result.status, 127, `${target}: ${JSON.stringify(result)}`);
    assert.equal(result.stdout, '', `${target}: fallback must not run`);
    assert.match(result.stderr, pattern, `${target}: ${result.stderr}`);
  }
});

test('cmd launcher source fails closed when IMPECCABLE_BIN is set but missing, a directory, or recursive', () => {
  const cmd = fs.readFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), 'utf8');
  assert.match(cmd, /if not exist "%IMPECCABLE_BIN%" goto bad_env_bin/);
  assert.match(cmd, /if exist "%IMPECCABLE_BIN%\\" goto bad_env_bin/);
  assert.match(cmd, /if \/I "%IMPECCABLE_BIN_LAUNCHER_GUARD%"=="%~f0" goto recursive_env_bin/);
  assert.match(cmd, /set "IMPECCABLE_BIN_LAUNCHER_GUARD=%~f0"/);
  assert.match(cmd, /:bad_env_bin[\s\S]*refusing to fall back[\s\S]*exit \/b 127/);
  assert.match(cmd, /:recursive_env_bin[\s\S]*recursed back into this skill launcher[\s\S]*exit \/b 127/);
});

test('cmd launcher fails closed on Windows when IMPECCABLE_BIN is missing, an empty directory, or points to itself', { skip: WINDOWS ? false : 'Windows-only cmd.exe check' }, async t => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-launcher-cmd-envbin-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const scripts = path.join(root, 'scripts');
  const home = path.join(root, 'home');
  const siblingDir = path.join(scripts, 'bin', 'windows-x64');
  fs.mkdirSync(siblingDir, { recursive: true });
  fs.mkdirSync(home, { recursive: true });
  fs.writeFileSync(path.join(scripts, 'VERSION'), '0.0.0-test\n');
  fs.copyFileSync(COMSPEC, path.join(siblingDir, 'impeccable.exe'));
  const launcher = path.join(scripts, 'impeccable.cmd');
  fs.copyFileSync(path.join(ROOT, 'skill/scripts/impeccable.cmd'), launcher);

  const missing = path.join(root, 'missing-bin.exe');
  const emptyDir = path.join(root, 'empty-dir');
  fs.mkdirSync(emptyDir);

  for (const [bad, pattern] of [
    [missing, /IMPECCABLE_BIN.*refusing to fall back/],
    [emptyDir, /IMPECCABLE_BIN.*refusing to fall back/],
    [launcher, /IMPECCABLE_BIN.*recursed back into this skill launcher.*refusing to fall back/],
  ]) {
    const env = {
      PATH: `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}`,
      HOME: home,
      USERPROFILE: home,
      TEMP: root,
      TMP: root,
      IMPECCABLE_HOME: path.join(root, 'cache'),
      IMPECCABLE_BIN: bad,
      SystemRoot: process.env.SystemRoot,
      ComSpec: COMSPEC,
      PROCESSOR_ARCHITECTURE: 'AMD64',
    };
    const result = await new Promise((resolve, reject) => {
      let stdout = '';
      let stderr = '';
      let timedOut = false;
      const child = spawn(COMSPEC, ['/d', '/s', '/c', `""${launcher}" /c echo fallback-ran"`], {
        env,
        cwd: root,
        windowsVerbatimArguments: true,
      });
      const timer = setTimeout(() => {
        timedOut = true;
        if (child.pid) {
          spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' });
        }
        try { child.kill('SIGKILL'); } catch { /* already gone */ }
      }, 10000);
      child.stdout.on('data', chunk => { stdout += chunk; });
      child.stderr.on('data', chunk => { stderr += chunk; });
      child.on('error', err => { clearTimeout(timer); reject(err); });
      child.on('close', (status, signal) => {
        clearTimeout(timer);
        resolve({ status, signal, timedOut, stdout, stderr });
      });
    });
    assert.equal(result.timedOut, false, `${bad}: timed out and killed child tree`);
    assert.equal(result.signal, null, `${bad}: ${JSON.stringify(result)}`);
    assert.equal(result.status, 127, `${bad}: ${JSON.stringify(result)}`);
    assert.equal(result.stdout.trim(), '', `${bad}: fallback must not run`);
    assert.match(result.stderr, pattern, `${bad}: ${result.stderr}`);
  }
});
