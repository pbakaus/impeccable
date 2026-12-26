/**
 * Guard tests for scripts/release.mjs, the tagging/publishing script for the
 * three independently versioned components. Until now it had zero coverage
 * while owning every refusal that protects a public release: dirty tree,
 * unpushed HEAD, existing tag, disagreeing manifests, missing changelog
 * entry, missing artifacts.
 *
 * The script resolves repoRoot from its own file location and runs top-level
 * code on import, so these tests copy it into a disposable git repo (with a
 * local bare `origin`) and spawn it exactly as a maintainer would. Every run
 * uses --dry-run, which skips all mutating steps (tag, push, gh release,
 * builds) but exercises every guard on the way there.
 */
import { describe, it, before, after, beforeEach } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { armLiveServerReaper, trackServerChild } from './lib/live-servers.mjs';

armLiveServerReaper();

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const RELEASE_SCRIPT = path.join(REPO_ROOT, 'scripts', 'release.mjs');

const CHANGELOG = `---
---
<article>
  <div class="changelog-version-header"><span class="cf-version">v1.2.3</span></div>
  <ul class="cf-items">
    <li><strong>Loader contract pinned.</strong> Uses <code>plugin.json</code> checks &amp; a <a href="https://example.com/docs">guide</a>.</li>
    <li><strong>Faster runner.</strong> Batched invocations cut wall time.</li>
  </ul>
</article>
<article>
  <div class="changelog-version-header"><span class="cf-version">CLI v9.9.9</span></div>
  <ul class="cf-items">
    <li><strong>New detect flags.</strong> Adds <code>--fast</code>.</li>
  </ul>
</article>
`;

function git(cwd, ...args) {
  return execFileSync('git', args, { cwd, encoding: 'utf-8' }).trim();
}

// The D4 engine release-order guard would otherwise probe the network for
// published engine assets, the engine source guard needs an engine tag the
// fixture does not have, and the Loop & fallback matrix gate needs a built
// engine binary. Most scenarios exercise none of them, so they start off;
// each guard's own scenarios switch it back on through `env`.
const ENGINE_GUARDS_OFF = {
  IMPECCABLE_SKIP_ENGINE_CHECK: '1',
  IMPECCABLE_SKIP_ENGINE_SOURCE_CHECK: '1',
  IMPECCABLE_SKIP_LOOP_MATRIX: '1',
};
// The pre-launch copy check asks the account server whether sign-in is open.
// A closed local port answers "no" at once, which is the state before launch.
const ACCOUNT_OFF = { IMPECCABLE_ACCOUNT_URL: 'http://127.0.0.1:9' };
let proRulesServer;
let proRulesUrl = '';

function runRelease(cwd, ...args) {
  return runReleaseWith({}, cwd, ...args);
}

function runReleaseWith(env, cwd, ...args) {
  try {
    const stdout = execFileSync(process.execPath, ['scripts/release.mjs', ...args, '--dry-run'], {
      cwd,
      encoding: 'utf-8',
      timeout: 60000,
      env: { ...process.env, ...ENGINE_GUARDS_OFF, ...ACCOUNT_OFF, IMPECCABLE_PRO_RULES_URL: proRulesUrl, ...env },
    });
    return { code: 0, stdout, stderr: '' };
  } catch (err) {
    return { code: err.status ?? 1, stdout: err.stdout ?? '', stderr: err.stderr ?? '' };
  }
}

describe('release.mjs guards', () => {
  let root;
  let workDir;
  let bareDir;
  let baselineSha;

  const write = (rel, contents) => {
    const abs = path.join(workDir, rel);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    fs.writeFileSync(abs, contents);
  };

  before(async () => {
    const serverScript = `
      const http = require('node:http');
      process.stdin.resume();
      process.stdin.on('end', () => process.exit(0));
      const server = http.createServer((req, res) => {
        if (req.url === '/cli/v1/releases/0.1.0') {
          res.writeHead(200, { 'content-type': 'application/json' });
          res.end(JSON.stringify({
            engine: '0.1.0',
            ready: true,
            targets: ['darwin-arm64', 'darwin-x64', 'linux-x64', 'linux-arm64', 'windows-x64'],
          }));
          return;
        }
        res.writeHead(404, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ engine: req.url.split('/').pop(), ready: false, missing: ['darwin-arm64'] }));
      });
      server.listen(0, '127.0.0.1', () => {
        process.stdout.write(String(server.address().port) + '\\n');
      });
    `;
    proRulesServer = trackServerChild(spawn(process.execPath, ['-e', serverScript], { stdio: ['pipe', 'pipe', 'inherit'] }));
    const port = await new Promise((resolve, reject) => {
      let buf = '';
      proRulesServer.stdout.on('data', (chunk) => {
        buf += chunk.toString('utf8');
        const nl = buf.indexOf('\n');
        if (nl !== -1) resolve(buf.slice(0, nl).trim());
      });
      proRulesServer.once('error', reject);
      proRulesServer.once('exit', (code) => reject(new Error(`proRulesServer exited early (${code})`)));
    });
    proRulesUrl = `http://127.0.0.1:${port}`;

    root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-release-'));
    bareDir = path.join(root, 'origin.git');
    workDir = path.join(root, 'work');
    execFileSync('git', ['init', '--bare', bareDir]);
    fs.mkdirSync(workDir);
    git(workDir, 'init', '-b', 'main');
    git(workDir, 'config', 'user.email', 'test@example.com');
    git(workDir, 'config', 'user.name', 'Release Test');

    fs.mkdirSync(path.join(workDir, 'scripts'));
    fs.copyFileSync(RELEASE_SCRIPT, path.join(workDir, 'scripts', 'release.mjs'));
    // release.mjs imports ./check-engine-release.mjs and ./fetch-engine.mjs
    // (and check-engine-release.mjs imports fetch-engine.mjs), so stage them
    // too or the dry runs fail to resolve the modules instead of exercising
    // the guard.
    for (const dep of ['check-engine-release.mjs', 'check-pro-rules.mjs', 'fetch-engine.mjs', 'sign-bundle.mjs', 'bundle-signing-keys.json', 'release-changelog.mjs', 'release-gates.mjs', 'loop-fallback-matrix.mjs']) {
      fs.copyFileSync(path.join(REPO_ROOT, 'scripts', dep), path.join(workDir, 'scripts', dep));
    }
    write('.claude-plugin/plugin.json', JSON.stringify({ name: 'impeccable', version: '1.2.3' }));
    write('.claude-plugin/marketplace.json', JSON.stringify({ plugins: [{ name: 'impeccable', version: '1.2.3' }] }));
    write('package.json', JSON.stringify({
      name: 'impeccable',
      version: '9.9.9',
      optionalDependencies: { '@impeccable/cli-darwin-arm64': '0.1.0', '@impeccable/cli-linux-x64': '0.1.0' },
    }));
    write('ENGINE_VERSION', '0.1.0\n');
    write('scripts/cli-pro-release-keys.json', JSON.stringify({ 'release-1': 'ab'.repeat(32) }));
    write('extension/manifest.json', JSON.stringify({ version: '2.0.0' }));
    write('site/pages/changelog.astro', CHANGELOG);
    write('dist/universal.zip', 'zip');
    write('dist/extension.zip', 'zip');
    write('dist/extension-firefox.zip', 'zip');

    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-m', 'fixture');
    git(workDir, 'remote', 'add', 'origin', bareDir);
    git(workDir, 'push', '-u', 'origin', 'main');
    baselineSha = git(workDir, 'rev-parse', 'HEAD');
  });

  after(() => {
    if (proRulesServer) proRulesServer.kill('SIGTERM');
    fs.rmSync(root, { recursive: true, force: true });
  });

  beforeEach(() => {
    // Undo whatever the previous scenario staged, on both ends: local tree
    // and tags back to the baseline commit, and origin force-reset too, since
    // several scenarios push commits or tags that would poison later ones.
    git(workDir, 'checkout', '--', '.');
    git(workDir, 'clean', '-fd');
    git(workDir, 'reset', '--hard', baselineSha);
    git(workDir, 'push', '--force', 'origin', 'main');
    for (const tag of git(workDir, 'tag').split('\n').filter(Boolean)) {
      git(workDir, 'tag', '-d', tag);
    }
    // --refs excludes the peeled `^{}` lines annotated tags produce, which
    // are not deletable refs and would abort the cleanup.
    for (const line of git(workDir, 'ls-remote', '--refs', '--tags', 'origin').split('\n').filter(Boolean)) {
      const ref = line.split('\t')[1];
      if (ref) git(workDir, 'push', 'origin', `:${ref}`);
    }
  });

  it('dry-runs a clean engine preflight and refuses non-dry-run standalone tagging', () => {
    const { code, stdout } = runRelease(workDir, 'engine');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /Engine 0\.1\.0/);
    assert.match(stdout, /2 platform package pins agree/);
    assert.doesNotMatch(stdout, /git tag -a engine-v0\.1\.0/);
    assert.doesNotMatch(stdout, /git push origin engine-v0\.1\.0/);
    assert.doesNotMatch(stdout, /gh release create/);
    assert.match(stdout, /gh workflow run release\.yml --ref main -f version=0\.1\.0/);

    let realCode = 0;
    let realStderr = '';
    try {
      execFileSync(process.execPath, ['scripts/release.mjs', 'engine'], {
        cwd: workDir,
        encoding: 'utf-8',
        env: { ...process.env, ...ENGINE_GUARDS_OFF, ...ACCOUNT_OFF, IMPECCABLE_PRO_RULES_URL: proRulesUrl },
      });
    } catch (err) {
      realCode = err.status ?? 1;
      realStderr = err.stderr ?? '';
    }
    assert.notEqual(realCode, 0);
    assert.match(realStderr, /Standalone engine releases are retired.*release\.yml/);
    assert.equal(git(workDir, 'tag', '-l', 'engine-v0.1.0').trim(), '');
  });

  it('engine: refuses when package.json platform pins disagree with ENGINE_VERSION', () => {
    write('ENGINE_VERSION', '0.2.0\n');
    git(workDir, 'commit', '-am', 'bump engine');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'engine');
    assert.notEqual(code, 0);
    assert.match(stderr, /pins @impeccable\/cli-darwin-arm64@0\.1\.0.*expected 0\.2\.0/);
  });

  it('engine: refuses when skill/scripts/VERSION disagrees with ENGINE_VERSION', () => {
    write('skill/scripts/VERSION', '0.0.9\n');
    git(workDir, 'add', 'skill/scripts/VERSION');
    git(workDir, 'commit', '-m', 'stale skill engine pin');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'engine');
    assert.notEqual(code, 0);
    assert.match(stderr, /skill\/scripts\/VERSION says 0\.0\.9; expected 0\.1\.0/);
  });

  it('engine: refuses when Cargo.toml [workspace.package] disagrees with ENGINE_VERSION', () => {
    write('Cargo.toml', '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "0.0.9"\n');
    git(workDir, 'add', 'Cargo.toml');
    git(workDir, 'commit', '-m', 'stale workspace version');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'engine');
    assert.notEqual(code, 0);
    assert.match(stderr, /Cargo\.toml \[workspace\.package\] says 0\.0\.9; expected 0\.1\.0/);
  });

  it('engine: refuses when Cargo.toml [workspace.package] version is missing or unreadable', () => {
    for (const [label, body] of [
      ['missing version key', '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2021"\n'],
      ['virtual workspace without workspace.package', '[workspace]\nmembers = []\n'],
    ]) {
      write('Cargo.toml', body);
      git(workDir, 'add', 'Cargo.toml');
      git(workDir, 'commit', '-m', label);
      git(workDir, 'push', 'origin', 'main');
      const { code, stderr } = runRelease(workDir, 'engine');
      assert.notEqual(code, 0, label);
      assert.match(stderr, /Cargo\.toml \[workspace\.package\] says \(missing\); expected 0\.1\.0/);
    }
  });

  it('engine: refuses with no Pro release key compiled in', () => {
    // Catches (launch review, 10 Nov): an engine tagged while scripts/cli-pro-release-keys.json
    // was {}, which ships a CLI where every Pro build fails its signature check.
    write('scripts/cli-pro-release-keys.json', '{}\n');
    git(workDir, 'commit', '-am', 'empty keyring');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'engine');
    assert.notEqual(code, 0);
    assert.match(stderr, /no Pro release key/);
  });

  it('engine: refuses a Pro release key that is not 64 hex characters', () => {
    write('scripts/cli-pro-release-keys.json', JSON.stringify({ 'release-1': 'not-a-key' }));
    git(workDir, 'commit', '-am', 'bad key');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'engine');
    assert.notEqual(code, 0);
    assert.match(stderr, /no Pro release key/);
  });

  it('engine: refuses a keyring with one valid key and one malformed entry', () => {
    // Catches (#1372 review): one valid key passed the check, but the engine rejects the
    // whole file when any entry is malformed, so it would ship trusting no key at all.
    write('scripts/cli-pro-release-keys.json', JSON.stringify({ 'release-1': 'ab'.repeat(32), 'release-2': 'AB'.repeat(32) }));
    git(workDir, 'commit', '-am', 'one bad key');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'engine');
    assert.notEqual(code, 0);
    assert.match(stderr, /no Pro release key.*invalid: "release-2"/);
  });

  // The lock guard runs real cargo against a one-crate workspace (no
  // dependencies, so it never needs the network). Skipped without cargo.
  const hasCargo = (() => {
    try {
      execFileSync('cargo', ['--version'], { stdio: 'ignore' });
      return true;
    } catch {
      return false;
    }
  })();
  const lockFixture = (lockedVersion) => {
    write('Cargo.toml', '[package]\nname = "fx"\nversion = "0.1.1"\nedition = "2021"\n\n[workspace]\n');
    write('src/lib.rs', '');
    write('Cargo.lock', `# This file is automatically @generated by Cargo.\n# It is not intended for manual editing.\nversion = 4\n\n[[package]]\nname = "fx"\nversion = "${lockedVersion}"\n`);
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-q', '-m', 'workspace fixture');
    git(workDir, 'push', '-q', 'origin', 'main');
  };

  it('engine: refuses a stale Cargo.lock before tagging, and passes a current one', { skip: !hasCargo && 'no cargo on PATH' }, () => {
    lockFixture('0.1.0');
    let r = runRelease(workDir, 'engine');
    assert.notEqual(r.code, 0);
    assert.match(r.stderr, /Cargo\.lock does not match the workspace manifests/);
    assert.doesNotMatch(r.stdout, /Creating annotated tag/);
    lockFixture('0.1.1');
    r = runRelease(workDir, 'engine');
    assert.equal(r.code, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /Cargo\.lock is current/);
  });

  it('engine: shows cargo\'s own error when the lock check fails for another reason', { skip: !hasCargo && 'no cargo on PATH' }, () => {
    write('Cargo.toml', '[package]\nname = "fx"\nthis is not toml\n');
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-q', '-m', 'broken manifest');
    git(workDir, 'push', '-q', 'origin', 'main');
    const r = runRelease(workDir, 'engine');
    assert.notEqual(r.code, 0);
    assert.match(r.stderr, /Could not check Cargo\.lock/);
    assert.doesNotMatch(r.stderr, /does not match the workspace manifests/);
  });

  it('engine: refuses when the tag already exists on origin', () => {
    git(workDir, 'tag', 'engine-v0.1.0');
    git(workDir, 'push', 'origin', 'engine-v0.1.0');
    git(workDir, 'tag', '-d', 'engine-v0.1.0');
    const { code, stderr } = runRelease(workDir, 'engine');
    assert.notEqual(code, 0);
    assert.match(stderr, /engine-v0\.1\.0 already exists on origin/);
  });

  // The engine source guard runs; the asset probe stays off unless a scenario
  // clears it too.
  const SOURCE_GUARD_ON = { IMPECCABLE_SKIP_ENGINE_SOURCE_CHECK: '' };
  // Annotated and pushed, as `release.mjs engine` makes it.
  const tagEngine = () => {
    git(workDir, 'tag', '-a', 'engine-v0.1.0', '-m', 'Engine 0.1.0');
    git(workDir, 'push', 'origin', 'engine-v0.1.0');
  };
  const moveEngineSourcePastTag = () => {
    tagEngine();
    write('crates/cli/src/main.rs', 'fn main() {}\n');
    git(workDir, 'add', 'crates');
    git(workDir, 'commit', '-m', 'engine change after engine-v0.1.0');
    git(workDir, 'push', 'origin', 'main');
  };

  it('skill: passes the engine source guard when nothing changed since the engine tag', () => {
    tagEngine();
    const { code, stdout } = runReleaseWith(SOURCE_GUARD_ON, workDir, 'skill');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /engine source unchanged since engine-v0\.1\.0/);
  });

  it('skill: refuses before the asset probe when crates/ changed since the engine tag', () => {
    moveEngineSourcePastTag();
    const { code, stdout, stderr } = runReleaseWith({ ...SOURCE_GUARD_ON, IMPECCABLE_SKIP_ENGINE_CHECK: '' }, workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /Refusing to release Skill 1\.2\.3: the engine source changed since engine-v0\.1\.0/);
    assert.match(stderr, /· crates\/cli\/src\/main\.rs/);
    assert.match(stderr, /Bump ENGINE_VERSION and release the engine first/);
    assert.doesNotMatch(stdout, /release assets are published/);
  });

  it('skill: counts files the engine compiles in from outside crates/', () => {
    tagEngine();
    fs.appendFileSync(path.join(workDir, 'scripts/bundle-signing-keys.json'), '\n');
    write('skill/scripts/live-browser-dom.js', '// page js\n');
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-m', 'embedded inputs change after engine-v0.1.0');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runReleaseWith(SOURCE_GUARD_ON, workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /· scripts\/bundle-signing-keys\.json/);
    assert.match(stderr, /· skill\/scripts\/live-browser-dom\.js/);
  });

  it('cli: counts an uncommitted engine source edit', () => {
    tagEngine();
    write('Cargo.toml', '[workspace]\n');
    git(workDir, 'add', 'Cargo.toml');
    const { code, stderr } = runReleaseWith(SOURCE_GUARD_ON, workDir, 'cli');
    assert.equal(code, 1);
    assert.match(stderr, /Refusing to release CLI 9\.9\.9/);
    assert.match(stderr, /· Cargo\.toml/);
  });

  it('skill: the source override lets a test-only engine change through', () => {
    moveEngineSourcePastTag();
    const { code, stdout } = runRelease(workDir, 'skill');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /Skipping engine source guard \(IMPECCABLE_SKIP_ENGINE_SOURCE_CHECK=1\)/);
  });

  it('skill: refuses when origin has no engine tag', () => {
    git(workDir, 'tag', '-a', 'engine-v0.1.0', '-m', 'Engine 0.1.0');
    const { code, stderr } = runReleaseWith(SOURCE_GUARD_ON, workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /origin has no engine-v0\.1\.0 tag/);
  });

  it('skill: refuses when the engine tag is not available locally', () => {
    tagEngine();
    git(workDir, 'tag', '-d', 'engine-v0.1.0');
    const { code, stderr } = runReleaseWith(SOURCE_GUARD_ON, workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /Tag engine-v0\.1\.0 is not available locally/);
    assert.match(stderr, /git fetch --force origin tag engine-v0\.1\.0/);
  });

  it('skill: refuses when the local engine tag moved away from origin\'s', () => {
    // Retagged locally at the newer tree, the diff alone would pass.
    moveEngineSourcePastTag();
    git(workDir, 'tag', '-f', '-a', 'engine-v0.1.0', '-m', 'Engine 0.1.0 retagged');
    const { code, stderr } = runReleaseWith(SOURCE_GUARD_ON, workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /Local tag engine-v0\.1\.0 differs from origin's/);
  });

  it('extension: never runs the engine source guard', () => {
    moveEngineSourcePastTag();
    // The fixture has no extension changelog entry, so reaching that refusal
    // proves the run went past where the source guard would have stopped it.
    const { stdout, stderr } = runReleaseWith({ ...SOURCE_GUARD_ON, IMPECCABLE_SKIP_ENGINE_CHECK: '' }, workDir, 'extension');
    assert.match(stderr, /No changelog entry found for "Extension v2\.0\.0"/);
    assert.doesNotMatch(stdout, /engine source/);
  });

  it('dry-runs a clean skill release end to end', () => {
    const { code, stdout } = runRelease(workDir, 'skill');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /Skill 1\.2\.3/);
    assert.match(stdout, /tag is free/);
    assert.match(stdout, /\[dry-run\] git tag -a skill-v1\.2\.3/);
    assert.match(stdout, /\[dry-run\] gh release create skill-v1\.2\.3/);
    assert.match(stdout, /1Password is not accessed/);
    assert.match(stdout, /gh release create[^\n]+universal\.zip\.sig\.json/);
    assert.equal(fs.existsSync(path.join(workDir, 'dist/universal.zip.sig.json')), false);
  });

  it('refuses a real release before tagging when signing is not configured', () => {
    const pkg = JSON.parse(fs.readFileSync(path.join(workDir, 'package.json'), 'utf8'));
    pkg.scripts = { 'build:release': 'node -e "process.exit(0)"' };
    write('package.json', JSON.stringify(pkg));
    git(workDir, 'add', 'package.json');
    git(workDir, 'commit', '-m', 'fixture build command');
    git(workDir, 'push', 'origin', 'main');
    assert.throws(() => execFileSync(process.execPath, ['scripts/release.mjs', 'skill'], {
      cwd: workDir, encoding: 'utf8', stdio: 'pipe',
      env: { ...process.env, ...ENGINE_GUARDS_OFF, ...ACCOUNT_OFF, IMPECCABLE_SIGNING_KEY_REF: '' },
    }), error => {
      assert.match(error.stderr, /Set IMPECCABLE_SIGNING_KEY_REF/);
      assert.doesNotMatch(error.stdout, /Creating annotated tag|Creating GitHub release/);
      return true;
    });
    assert.equal(git(workDir, 'tag'), '');
    assert.equal(git(workDir, 'ls-remote', '--tags', 'origin'), '');
  });

  it('refuses before tagging when the signer returns without creating the sidecar', () => {
    const pkg = JSON.parse(fs.readFileSync(path.join(workDir, 'package.json'), 'utf8'));
    pkg.scripts = { 'build:release': 'node -e "process.exit(0)"' };
    write('package.json', JSON.stringify(pkg));
    // Stub only inside this disposable repository. No 1Password access, tags,
    // or real GitHub publication can occur even if the assertion regresses.
    write('scripts/sign-bundle.mjs', 'export function signReleaseBundle() {}\n');
    const releaseSource = fs.readFileSync(RELEASE_SCRIPT, 'utf8');
    const tagStep = 'step(`Creating annotated tag ${tag}`);';
    assert.ok(releaseSource.includes(tagStep), 'fixture must intercept the tag step');
    write('scripts/release.mjs', releaseSource.replace(
      tagStep,
      'throw new Error("UNEXPECTED_TAG_STEP");'
    ));
    git(workDir, 'add', 'package.json', 'scripts/sign-bundle.mjs', 'scripts/release.mjs');
    git(workDir, 'commit', '-m', 'fixture signer with missing output');
    git(workDir, 'push', 'origin', 'main');
    assert.throws(() => execFileSync(process.execPath, ['scripts/release.mjs', 'skill'], {
      cwd: workDir, encoding: 'utf8', stdio: 'pipe',
      env: { ...process.env, ...ENGINE_GUARDS_OFF, ...ACCOUNT_OFF },
    }), error => {
      assert.match(error.stderr, /Missing artifact: dist\/universal\.zip\.sig\.json/);
      assert.doesNotMatch(error.stderr, /UNEXPECTED_TAG_STEP/);
      return true;
    });
    assert.equal(git(workDir, 'tag'), '');
    assert.equal(git(workDir, 'ls-remote', '--tags', 'origin'), '');
  });

  it('converts the changelog entry to markdown release notes', () => {
    const { code, stdout } = runRelease(workDir, 'skill');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /- \*\*Loader contract pinned\.\*\* Uses `plugin\.json` checks & a \[guide\]\(https:\/\/example\.com\/docs\)\./);
    assert.match(stdout, /- \*\*Faster runner\.\*\*/);
  });

  it('renders a tweet within the 280-char limit with the release URL', () => {
    const { code, stdout } = runRelease(workDir, 'skill');
    assert.equal(code, 0, stdout);
    const tweetMatch = stdout.match(/--- Tweet \((\d+)\/280 chars\)[^\n]*---\n([\s\S]*?)\n--- end tweet ---/);
    assert.ok(tweetMatch, `no tweet block in output:\n${stdout}`);
    assert.ok(Number(tweetMatch[1]) <= 280);
    assert.match(tweetMatch[2], /Impeccable v1\.2\.3 is out\./);
    assert.match(tweetMatch[2], /releases\/tag\/skill-v1\.2\.3/);
    assert.match(tweetMatch[2], /• Loader contract pinned/);
  });

  it('matches the prefixed changelog label for the CLI component', () => {
    const { code, stdout } = runRelease(workDir, 'cli');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /CLI 9\.9\.9/);
    assert.match(stdout, /- \*\*New detect flags\.\*\*/);
  });

  it('cli: refuses when production Pro rules are missing or unreachable, even with IMPECCABLE_SKIP_ENGINE_CHECK=1', () => {
    write('ENGINE_VERSION', '0.1.99\n');
    write('package.json', JSON.stringify({
      name: 'impeccable',
      version: '9.9.9',
      optionalDependencies: { '@impeccable/cli-darwin-arm64': '0.1.99', '@impeccable/cli-linux-x64': '0.1.99' },
    }));
    git(workDir, 'commit', '-qam', 'bump engine without pro rules');
    git(workDir, 'push', '-q', 'origin', 'main');

    const missing = runReleaseWith({ IMPECCABLE_SKIP_ENGINE_CHECK: '1' }, workDir, 'cli');
    assert.equal(missing.code, 1);
    assert.match(missing.stderr, /Refusing to publish impeccable: production Pro rules for engine 0\.1\.99 are not published yet \(missing: darwin-arm64\)\./);
    assert.doesNotMatch(missing.stdout, /Creating annotated tag/);

    const unreachable = runReleaseWith({ IMPECCABLE_SKIP_ENGINE_CHECK: '1', IMPECCABLE_PRO_RULES_URL: 'http://127.0.0.1:9' }, workDir, 'cli');
    assert.equal(unreachable.code, 1);
    assert.match(unreachable.stderr, /Refusing to publish impeccable: could not verify production Pro rules for engine 0\.1\.99/);
    assert.doesNotMatch(unreachable.stdout, /Creating annotated tag/);
  });

  // cli-v4.13.3's prerelease notes named Pro before launch. The entry is
  // public the moment the tag is, so the words stop the release.
  const preLaunchEntry = () => {
    write('site/pages/changelog.astro', CHANGELOG.replace(
      '<li><strong>New detect flags.</strong> Adds <code>--fast</code>.</li>',
      '<li><strong>Designer.</strong> With Impeccable Pro, pick a variant once you sign in to your account.</li>',
    ));
    git(workDir, 'commit', '-qam', 'pre-launch words');
    git(workDir, 'push', '-q', 'origin', 'main');
  };

  it('refuses release notes that name Pro or an account while sign-in is off', () => {
    preLaunchEntry();
    const { code, stderr, stdout } = runRelease(workDir, 'cli');
    assert.equal(code, 1, stdout);
    assert.match(stderr, /sign-in is not open yet/);
    assert.match(stderr, /"Pro"/);
    assert.match(stderr, /"sign in"/);
    assert.match(stderr, /"account"/);
    assert.match(stderr, /--allow-prelaunch-copy/);
    assert.doesNotMatch(stdout, /Creating annotated tag/);
  });

  it('catches a sign-in split across source lines, by a tag or by &nbsp;', () => {
    write('site/pages/changelog.astro', CHANGELOG.replace(
      '<li><strong>New detect flags.</strong> Adds <code>--fast</code>.</li>',
      '<li><strong>Designer.</strong> Once you sign\n      in, it connects.</li>\n    <li>Then sign <em>in</em> again, or log&nbsp;in.</li>',
    ));
    git(workDir, 'commit', '-qam', 'formatted pre-launch words');
    git(workDir, 'push', '-q', 'origin', 'main');
    const { code, stderr, stdout } = runRelease(workDir, 'cli');
    assert.equal(code, 1, stdout);
    assert.match(stderr, /item 2 "sign in"/);
    assert.match(stderr, /item 3 "sign in"/);
    assert.match(stderr, /item 3 "log in"/);
  });

  it('ships pre-launch words with --allow-prelaunch-copy, and says so', () => {
    preLaunchEntry();
    const { code, stdout } = runRelease(workDir, 'cli', '--allow-prelaunch-copy');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /--allow-prelaunch-copy: shipping pre-launch words on purpose/);
  });

  it('passes an entry with no pre-launch words', () => {
    const { code, stdout } = runRelease(workDir, 'cli');
    assert.equal(code, 0, stdout);
    assert.match(stdout, /names no Pro, account, sign-in or subscription/);
  });

  // --channel beta (REN-2897): released from an unmerged release/… branch, so
  // main's copies stay on stable. `bump` stages the version on the branch.
  const onReleaseBranch = (name, bump, fn) => {
    git(workDir, 'checkout', '-q', '-b', name);
    try {
      if (bump) {
        bump();
        git(workDir, 'add', '-A');
        git(workDir, 'commit', '-q', '-m', 'release bump');
      }
      git(workDir, 'push', '-q', '-u', 'origin', name);
      return fn();
    } finally {
      git(workDir, 'checkout', '-q', '-f', 'main');
      git(workDir, 'branch', '-q', '-D', name);
      git(workDir, 'push', '-q', 'origin', `:refs/heads/${name}`);
    }
  };
  const bumpSkill = () => {
    write('.claude-plugin/plugin.json', JSON.stringify({ name: 'impeccable', version: '1.2.4' }));
    write('.claude-plugin/marketplace.json', JSON.stringify({ plugins: [{ name: 'impeccable', version: '1.2.4' }] }));
    write('site/pages/changelog.astro', CHANGELOG.replace('v1.2.3', 'v1.2.4'));
  };
  const bumpCli = (publishConfig) => () => {
    const pkg = JSON.parse(fs.readFileSync(path.join(workDir, 'package.json'), 'utf8'));
    pkg.version = '9.9.10';
    if (publishConfig) pkg.publishConfig = publishConfig;
    write('package.json', JSON.stringify(pkg));
    write('site/pages/changelog.astro', CHANGELOG.replace('CLI v9.9.9', 'CLI v9.9.10'));
  };

  it('beta: dry-runs a skill release from its release branch as a prerelease', () => {
    onReleaseBranch('release/skill-1.2.4', bumpSkill, () => {
      const { code, stdout } = runRelease(workDir, 'skill', '--channel', 'beta');
      assert.equal(code, 0, stdout);
      assert.match(stdout, /release\/skill-1\.2\.4 is not on main/);
      assert.match(stdout, /\[dry-run\] gh release create skill-v1\.2\.4 --title "Skill 1\.2\.4 \(beta\)"[^\n]+--prerelease --latest=false/);
      assert.match(stdout, /skill:publish-pointer 1\.2\.4 --channel beta/);
      assert.match(stdout, /Do not merge this release branch/);
      assert.doesNotMatch(stdout, /impeccable\.style still serves/);
    });
  });

  it('beta: refuses outside a release/… branch', () => {
    const { code, stderr } = runRelease(workDir, 'skill', '--channel=beta');
    assert.notEqual(code, 0);
    assert.match(stderr, /runs from its release\/… branch, not main/);
  });

  it('beta: refuses a release branch whose HEAD is already on main', () => {
    onReleaseBranch('release/skill-1.2.3', null, () => {
      const { code, stderr } = runRelease(workDir, 'skill', '--channel', 'beta');
      assert.notEqual(code, 0);
      assert.match(stderr, /HEAD is already on main/);
    });
  });

  it('beta: refuses when main already carries this version', () => {
    // A branch ahead of main but at main's version: the bump already merged.
    onReleaseBranch('release/skill-again', () => write('notes.txt', 'later commit'), () => {
      const { code, stderr } = runRelease(workDir, 'skill', '--channel', 'beta');
      assert.notEqual(code, 0);
      assert.match(stderr, /main's \.claude-plugin\/plugin\.json already says 1\.2\.3/);
    });
  });

  it('beta: the CLI refuses without publishConfig.tag beta, and passes with it', () => {
    onReleaseBranch('release/cli-9.9.10', bumpCli(null), () => {
      const { code, stderr } = runRelease(workDir, 'cli', '--channel', 'beta');
      assert.notEqual(code, 0);
      assert.match(stderr, /"publishConfig": \{"tag": "beta"\}/);
    });
    onReleaseBranch('release/cli-9.9.10', bumpCli({ tag: 'beta' }), () => {
      const { code, stdout } = runRelease(workDir, 'cli', '--channel', 'beta');
      assert.equal(code, 0, stdout);
      assert.match(stdout, /npm publishes to the beta tag/);
      assert.match(stdout, /--prerelease --latest=false/);
      assert.match(stdout, /npm view impeccable@beta version should print 9\.9\.10/);
      assert.doesNotMatch(stdout, /Run `npm publish` next/);
    });
  });

  it('a stable CLI release refuses the beta publishConfig, which would publish to beta', () => {
    bumpCli({ tag: 'beta' })();
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-q', '-m', 'beta publishConfig left on main');
    git(workDir, 'push', '-q', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'cli');
    assert.notEqual(code, 0);
    assert.match(stderr, /npm publish would land on the beta tag/);
  });

  it('beta: refuses a channel on components that have none, and an unknown channel', () => {
    for (const comp of ['engine', 'extension']) {
      const { code, stderr } = runRelease(workDir, comp, '--channel', 'beta');
      assert.notEqual(code, 0, comp);
      assert.match(stderr, /has no channel/);
    }
    const { code, stderr } = runRelease(workDir, 'skill', '--channel', 'nightly');
    assert.notEqual(code, 0);
    assert.match(stderr, /Unknown channel "nightly"/);
  });

  it('refuses an unknown component', () => {
    const { code, stderr } = runRelease(workDir, 'website');
    assert.equal(code, 1);
    assert.match(stderr, /usage: release\.mjs/);
  });

  it('refuses a dirty working tree', () => {
    write('README.md', 'uncommitted');
    const { code, stderr } = runRelease(workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /Working tree is dirty/);
  });

  it('refuses when HEAD is ahead of origin', () => {
    write('note.txt', 'ahead');
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-m', 'unpushed');
    const { code, stderr } = runRelease(workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /Push your commits first/);
  });

  it('refuses when the tag already exists locally', () => {
    git(workDir, 'tag', 'skill-v1.2.3');
    const { code, stderr } = runRelease(workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /already exists locally/);
  });

  it('refuses when the tag already exists on origin', () => {
    git(workDir, 'tag', 'skill-v1.2.3');
    git(workDir, 'push', 'origin', 'skill-v1.2.3');
    git(workDir, 'tag', '-d', 'skill-v1.2.3');
    const { code, stderr } = runRelease(workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /already exists on origin/);
  });

  it('refuses when plugin.json and marketplace.json disagree', () => {
    write('.claude-plugin/marketplace.json', JSON.stringify({ plugins: [{ name: 'impeccable', version: '1.0.0' }] }));
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-m', 'mismatch');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /disagree\. Bump both\./);
  });

  it('refuses when the changelog entry is missing', () => {
    write('extension/manifest.json', JSON.stringify({ version: '3.0.0' }));
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-m', 'bump without changelog');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'extension');
    assert.equal(code, 1);
    assert.match(stderr, /No changelog entry found for "Extension v3\.0\.0"/);
  });

  // Catches an extension released with walk helpers older than the web app's (its stand-in and secret-typing fixes
  // shipped nowhere): the release reads pristine main's PAGE_HELPERS_HASH and refuses any other.
  it('extension: refuses walk helpers that differ from pristine main, and passes ones that match', () => {
    const pristine = path.join(root, 'pristine');
    const pristineOrigin = path.join(root, 'pristine-origin.git');
    execFileSync('git', ['init', '--bare', pristineOrigin]);
    fs.mkdirSync(path.join(pristine, 'src', 'outings'), { recursive: true });
    git(pristine, 'init', '-b', 'main');
    git(pristine, 'config', 'user.email', 'test@example.com');
    git(pristine, 'config', 'user.name', 'Release Test');
    fs.writeFileSync(path.join(pristine, 'src', 'outings', 'page-helpers.ts'), "export const PAGE_HELPERS_HASH = 'aaaa1111';\n");
    git(pristine, 'add', '-A');
    git(pristine, 'commit', '-m', 'helpers');
    git(pristine, 'remote', 'add', 'origin', pristineOrigin);
    git(pristine, 'push', '-u', 'origin', 'main');
    const release = (hash) => {
      write('site/pages/changelog.astro', `${CHANGELOG}<article>\n  <div class="changelog-version-header"><span class="cf-version">Extension v2.0.0</span></div>\n  <ul class="cf-items">\n    <li><strong>Walks.</strong> Fresh helpers.</li>\n  </ul>\n</article>\n`);
      write('extension/walks/page-helpers.js', `export const HASH = '${hash}';\n`);
      git(workDir, 'add', '-A');
      git(workDir, 'commit', '-m', `helpers ${hash}`);
      git(workDir, 'push', 'origin', 'main');
      return runReleaseWith({ PRISTINE_DIR: pristine }, workDir, 'extension');
    };
    const stale = release('bbbb2222');
    assert.equal(stale.code, 1);
    assert.match(stale.stderr, /walk helpers bbbb2222, but pristine main has aaaa1111/);
    const fresh = release('aaaa1111');
    assert.match(fresh.stdout, /walk helpers aaaa1111 match pristine main/);
  });

  it('refuses when a release artifact is missing', () => {
    fs.rmSync(path.join(workDir, 'dist/universal.zip'));
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-m', 'drop artifact');
    git(workDir, 'push', 'origin', 'main');
    const { code, stderr } = runRelease(workDir, 'skill');
    assert.equal(code, 1);
    assert.match(stderr, /Missing artifact: dist\/universal\.zip/);
  });

  it('loop-fallback-matrix gate: refuses skill, cli, extension, and engine on failure and passes on green', () => {
    const pristine = path.join(root, 'pristine-matrix');
    const pristineOrigin = path.join(root, 'pristine-matrix-origin.git');
    execFileSync('git', ['init', '--bare', pristineOrigin]);
    fs.mkdirSync(path.join(pristine, 'src', 'outings'), { recursive: true });
    git(pristine, 'init', '-b', 'main');
    git(pristine, 'config', 'user.email', 'test@example.com');
    git(pristine, 'config', 'user.name', 'Release Test');
    fs.writeFileSync(path.join(pristine, 'src', 'outings', 'page-helpers.ts'), "export const PAGE_HELPERS_HASH = 'aaaa1111';\n");
    git(pristine, 'add', '-A');
    git(pristine, 'commit', '-m', 'helpers');
    git(pristine, 'remote', 'add', 'origin', pristineOrigin);
    git(pristine, 'push', '-u', 'origin', 'main');

    write('site/pages/changelog.astro', `${CHANGELOG}<article>\n  <div class="changelog-version-header"><span class="cf-version">Extension v2.0.0</span></div>\n  <ul class="cf-items">\n    <li><strong>Walks.</strong> Fresh helpers.</li>\n  </ul>\n</article>\n`);
    write('extension/walks/page-helpers.js', "export const HASH = 'aaaa1111';\n");
    write('dist/extension-reviewer-test.zip', 'zip');
    write('scripts/loop-fallback-matrix.mjs', 'console.log("CLI/MCP Loop & Fallback Matrix: 127/128 passed (1 failed)");\nprocess.exit(1);\n');
    git(workDir, 'add', '-A');
    git(workDir, 'commit', '-m', 'failing matrix stub');
    git(workDir, 'push', 'origin', 'main');

    const gateEnv = { IMPECCABLE_SKIP_LOOP_MATRIX: '', PRISTINE_DIR: pristine };
    for (const comp of ['skill', 'cli', 'extension', 'engine']) {
      const { code, stdout, stderr } = runReleaseWith(gateEnv, workDir, comp);
      assert.equal(code, 1, `${comp} should refuse when matrix fails`);
      assert.match(stderr, /127\/128 passed \(1 failed\)/);
      assert.match(stderr, /Loop & fallback release gate failed/);
      assert.doesNotMatch(stdout, /Creating annotated tag|Signing universal\.zip/);
    }

    write('scripts/loop-fallback-matrix.mjs', 'console.log("CLI/MCP Loop & Fallback Matrix: 128/128 passed (0 failed)");\n');
    git(workDir, 'add', 'scripts/loop-fallback-matrix.mjs');
    git(workDir, 'commit', '-m', 'passing matrix stub');
    git(workDir, 'push', 'origin', 'main');

    for (const comp of ['skill', 'cli', 'extension', 'engine']) {
      const { code, stdout, stderr } = runReleaseWith(gateEnv, workDir, comp);
      assert.equal(code, 0, `${comp} should pass when matrix passes:\n${stdout}\n${stderr}`);
      assert.match(stdout, /CLI\/MCP Loop & Fallback Matrix: 128\/128 passed \(0 failed\)/);
    }
  });
});

describe('loop-fallback-matrix helpers', async () => {
  const matrix = await import('../scripts/loop-fallback-matrix.mjs');

  it('evaluates loop-applications status cleanly on Linux and macOS', () => {
    const linuxOk = matrix.evaluateLoopApplicationsStatus({
      status: 1,
      stdout: JSON.stringify({
        ok: false,
        error: "Impeccable Loop is only available on macOS.\nYour agents can still use Impeccable's tools here: `npx impeccable loop connect --mcp-only`.",
      }),
      platform: 'linux',
      appInRoot: false,
      requireSystemApp: false,
    });
    assert.equal(linuxOk.ok, true);
    assert.match(linuxOk.unobserved, /non-macOS host/);

    const linuxRequireApp = matrix.evaluateLoopApplicationsStatus({
      status: 1,
      stdout: JSON.stringify({ ok: false, error: 'Impeccable Loop is only available on macOS.' }),
      platform: 'linux',
      appInRoot: false,
      requireSystemApp: true,
    });
    assert.equal(linuxRequireApp.ok, false);

    const macPresent = matrix.evaluateLoopApplicationsStatus({
      status: 0,
      stdout: JSON.stringify({ loop: { installed: true } }),
      platform: 'darwin',
      appInRoot: true,
      requireSystemApp: true,
    });
    assert.equal(macPresent.ok, true);
    assert.equal(macPresent.unobserved, undefined);

    const macMissing = matrix.evaluateLoopApplicationsStatus({
      status: 0,
      stdout: JSON.stringify({ loop: { installed: false } }),
      platform: 'darwin',
      appInRoot: true,
      requireSystemApp: false,
    });
    assert.equal(macMissing.ok, false);
  });

  it('seeds matching OAuth subject on both state.json and uploads.json', () => {
    const home = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-matrix-seed-'));
    try {
      const issuer = 'http://127.0.0.1:49999';
      matrix.seedSignedInHome(home, issuer, { critiquesUploadOn: true, withTasteScope: true });
      const accountRoot = path.join(home, 'account');
      const [digestDir] = fs.readdirSync(accountRoot);
      assert.ok(digestDir, 'expected seeded account directory');
      const state = JSON.parse(fs.readFileSync(path.join(accountRoot, digestDir, 'state.json'), 'utf8'));
      const uploads = JSON.parse(fs.readFileSync(path.join(accountRoot, digestDir, 'uploads.json'), 'utf8'));
      assert.equal(typeof state.subject, 'string');
      assert.ok(state.subject.length > 0 && !/\s/.test(state.subject));
      assert.equal(uploads.subject, state.subject);
      assert.deepEqual(uploads.on, ['setup', 'critiques']);
    } finally {
      fs.rmSync(home, { recursive: true, force: true });
    }
  });
});

describe('release.mjs engine source paths', () => {
  it('cover every file the crates compile in from outside the workspace', () => {
    const source = fs.readFileSync(RELEASE_SCRIPT, 'utf8');
    const listed = source.match(/const ENGINE_SOURCE_PATHS = (\[[\s\S]*?\]);/);
    assert.ok(listed, 'ENGINE_SOURCE_PATHS not found in release.mjs');
    const pathspecs = new Function(`return ${listed[1]}`)();
    const covered = new Set(git(REPO_ROOT, 'ls-files', '--', ...pathspecs).split('\n'));
    const tracked = git(REPO_ROOT, 'ls-files').split('\n');

    const embedded = new Set();
    const crates = path.join(REPO_ROOT, 'crates');
    for (const rel of fs.readdirSync(crates, { recursive: true })) {
      if (!/^[^/\\]+[/\\]src[/\\].*\.rs$/.test(rel)) continue;
      const file = path.join(crates, rel);
      // Test modules close their files and embed fixtures the binary never
      // carries, so read only what precedes the first one.
      const shipped = fs.readFileSync(file, 'utf8').split('#[cfg(test)]')[0];
      // concat!("dir/", $name) embeds a whole directory's worth of names.
      for (const [, literal] of shipped.matchAll(/include_(?:str|bytes)!\(\s*(?:concat!\(\s*)?"([^"]+)"/g)) {
        const target = path.relative(REPO_ROOT, path.resolve(path.dirname(file), literal)).split(path.sep).join('/');
        if (target.startsWith('crates/')) continue;
        if (literal.endsWith('/')) {
          for (const f of tracked) if (f.startsWith(`${target}/`)) embedded.add(f);
        } else {
          embedded.add(target);
        }
      }
    }

    assert.ok(embedded.has('scripts/bundle-signing-keys.json'), 'the scan found none of the known embeds');
    assert.deepEqual([...embedded].filter((f) => !covered.has(f)), []);
  });
});
