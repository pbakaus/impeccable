#!/usr/bin/env node
/**
 * Try a commit of the Chrome extension in one command, with nothing to set up and nothing left behind:
 *
 *   curl -fsSL https://raw.githubusercontent.com/pbakaus/impeccable/<this script's commit>/scripts/try-extension.mjs | node - <commit>
 *
 * It fetches <commit> of pbakaus/impeccable into a folder of its own, builds the extension there (the detector's
 * WebAssembly too), and opens Chrome for Testing with a fresh profile holding only that extension, pointed at the
 * staging server. Branded Chrome no longer loads an unpacked extension from the command line, so it uses Chrome for
 * Testing, downloading it once if it isn't on this Mac. It opens a public test form (httpbin.org's order form), where a
 * journey started from the side panel asks in its pill before it submits. Closing that Chrome (or Ctrl+C here) deletes
 * the folder and the profile. The Rust build cache stays in ~/.impeccable-try/extension-target, so a
 * second try builds in seconds.
 *
 * Needs git, Rust (cargo with the wasm32 target, as the extension build does) and Node 22 or later.
 * For checking the script itself: IMPECCABLE_TRY_HEADLESS=1 runs Chrome headless, IMPECCABLE_TRY_PORT fixes its
 * debugging port, and IMPECCABLE_TRY_CHECK=1 exits once the extension is up.
 */
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:net';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';

const REPO = 'https://github.com/pbakaus/impeccable.git';
const ID = 'apffhogljdpdafpcjokfkgbcmhldjmpi';
const STAGING = 'https://api.impeccable-staging.style';
const FORM = 'https://httpbin.org/forms/post';
const HEADLESS = process.env.IMPECCABLE_TRY_HEADLESS === '1';
const CHECK = process.env.IMPECCABLE_TRY_CHECK === '1';
const commit = process.argv.slice(2).find((arg) => arg !== '-');
// The full 40 characters: GitHub fetches a commit by its whole id, never a short one.
if (!commit || !/^[0-9a-f]{40}$/.test(commit)) {
  console.error('Give the full commit to try (all 40 characters): … | node - <commit>');
  process.exit(1);
}

const say = (line) => console.log(`\n→ ${line}`);
const run = (cmd, args, opts = {}) => execFileSync(cmd, args, { stdio: 'inherit', ...opts });
const scratch = mkdtempSync(join(tmpdir(), 'impeccable-try-extension-'));
let chrome = null;
let cleaned = false;
function clean() {
  if (cleaned) return;
  cleaned = true;
  try { chrome?.kill(); } catch { /* gone already */ }
  rmSync(scratch, { recursive: true, force: true });
  console.log('\nCleaned up: the build and the Chrome profile are gone.');
}
process.on('SIGINT', () => { clean(); process.exit(0); });
process.on('SIGTERM', () => { clean(); process.exit(0); });

try {
  say(`Fetching ${commit.slice(0, 12)}`);
  const tree = join(scratch, 'impeccable');
  run('git', ['init', '-q', tree]);
  run('git', ['-C', tree, 'fetch', '-q', '--depth', '1', REPO, commit]);
  run('git', ['-C', tree, 'checkout', '-q', '--detach', 'FETCH_HEAD']);
  const sha = execFileSync('git', ['-C', tree, 'rev-parse', 'HEAD'], { encoding: 'utf8' }).trim();

  say('Building the extension (a few minutes the first time, seconds after)');
  const target = join(homedir(), '.impeccable-try', 'extension-target');
  mkdirSync(target, { recursive: true });
  run('cargo', ['run', '--quiet', '--manifest-path', join(tree, 'Cargo.toml'), '--package', 'xtask', '--', 'bundle'], { env: { ...process.env, CARGO_TARGET_DIR: target } });
  const extension = join(tree, 'extension');
  writeFileSync(join(extension, 'BUILD_COMMIT'), `${sha}\n`);

  say('Finding Chrome for Testing');
  const browser = chromeForTesting() ?? (run('npx', ['-y', '@puppeteer/browsers', 'install', 'chrome@stable', '--path', join(homedir(), '.cache', 'puppeteer')]), chromeForTesting());
  if (!browser) throw new Error('Chrome for Testing could not be found or installed');

  const port = Number(process.env.IMPECCABLE_TRY_PORT) || await freePort();
  say('Opening Chrome with only this extension, pointed at staging');
  chrome = spawn(browser, [
    `--user-data-dir=${join(scratch, 'profile')}`, `--load-extension=${extension}`, `--disable-extensions-except=${extension}`,
    `--remote-debugging-port=${port}`, '--no-first-run', '--no-default-browser-check', '--disable-search-engine-choice-screen',
    ...(HEADLESS ? ['--headless=new'] : []), FORM,
  ], { stdio: 'ignore' });
  chrome.on('exit', () => { clean(); process.exit(0); });
  await pointAtStaging(port);
  console.log(`\n✓ Ready: the extension at ${sha.slice(0, 12)}, against staging, with the test form open.`);
  if (CHECK) { clean(); process.exit(0); }
  console.log('  Close that Chrome window when you’re done; everything it made goes with it.');
} catch (err) {
  console.error(`\n✗ ${err.message}`);
  clean();
  process.exit(1);
}

/** The newest Chrome for Testing puppeteer installed, if any. */
function chromeForTesting() {
  const root = join(homedir(), '.cache', 'puppeteer', 'chrome');
  if (!existsSync(root)) return null;
  const builds = readdirSync(root).filter((name) => name.startsWith('mac')).sort((a, b) => version(b) - version(a));
  for (const build of builds) {
    for (const arch of ['chrome-mac-arm64', 'chrome-mac-x64']) {
      const bin = join(root, build, arch, 'Google Chrome for Testing.app', 'Contents', 'MacOS', 'Google Chrome for Testing');
      if (existsSync(bin)) return bin;
    }
  }
  return null;
}
function version(name) { return (name.split('-')[1] ?? '').split('.').reduce((sum, part) => sum * 10000 + Number(part || 0), 0); }

function freePort() {
  return new Promise((done) => { const probe = createServer().listen(0, () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
}

/**
 * Points the extension at staging as its Options page's Server field does: the worker's own `server` answer, asked from
 * that page (the worker takes it from no other). No reload: Chrome doesn't bring back an extension loaded from the
 * command line after one.
 */
async function pointAtStaging(port) {
  const cdp = `http://127.0.0.1:${port}`;
  let worker = null;
  for (let tries = 0; !worker && tries < 100; tries++) {
    const list = await fetch(`${cdp}/json/list`).then((r) => r.json()).catch(() => []);
    worker = list.find((t) => t.type === 'service_worker' && t.url.startsWith(`chrome-extension://${ID}/`));
    if (!worker) await new Promise((r) => setTimeout(r, 200));
  }
  if (!worker) throw new Error(`the extension didn't start in Chrome (no worker for ${ID})`);
  const options = await fetch(`${cdp}/json/new?chrome-extension://${ID}/popup/settings.html`, { method: 'PUT' }).then((r) => r.json());
  const ws = new WebSocket(options.webSocketDebuggerUrl);
  await new Promise((done, fail) => { ws.onopen = done; ws.onerror = () => fail(new Error('could not reach the extension')); });
  let asked = 0;
  const evaluate = (expression) => new Promise((done) => {
    const id = ++asked;
    ws.addEventListener('message', function answer(m) { const d = JSON.parse(m.data); if (d.id === id) { ws.removeEventListener('message', answer); done(d.result?.result?.value); } });
    ws.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }));
  });
  for (let tries = 0; (await evaluate(`typeof chrome?.runtime?.sendMessage === 'function'`)) !== true; tries++) {
    if (tries === 50) throw new Error('the extension’s Options page never loaded');
    await new Promise((r) => setTimeout(r, 100));
  }
  const said = await evaluate(`chrome.runtime.sendMessage({ account: 'server', server: ${JSON.stringify(STAGING)} }).then((a) => a?.server ?? (a?.ok === false ? 'refused: ' + a.why : 'set'))`);
  ws.close();
  await fetch(`${cdp}/json/close/${options.id}`).catch(() => undefined);
  if (said !== STAGING && said !== 'set') throw new Error(`the extension didn't take the staging server (${said})`);
}
