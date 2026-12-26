/**
 * scripts/release-gates.mjs: each gate's refusal and pass on a small fixture.
 * Git gates run against a disposable repo with a local bare origin; the lock
 * gate gets a fake `cargo`, so no toolchain or network is needed.
 */
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import {
  versionsGate, autoBumpVersionsGate, lockGate, proKeyringGate, changelogGate, notesGate, tagsGate, branchGate,
  signedOutGate, paragraphs, runGates, workspaceVersion,
  prelaunchWords, prelaunchCopyGate, signInOffered, fetchEngineIntegrities,
} from '../scripts/release-gates.mjs';
import { resolveAutoBumpResume } from '../scripts/release-bump.mjs';

const V = '4.14.0';
const git = (cwd, ...args) => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();

function writeAll(root, files) {
  for (const [rel, body] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
    fs.writeFileSync(path.join(root, rel), typeof body === 'string' ? body : JSON.stringify(body));
  }
}

const agreeing = (v = V) => ({
  '.claude-plugin/plugin.json': { version: v },
  '.claude-plugin/marketplace.json': { plugins: [{ version: v }] },
  'package.json': { name: 'impeccable', version: v, optionalDependencies: { '@impeccable/cli-linux-x64': v } },
  ENGINE_VERSION: `${v}\n`,
  'skill/scripts/VERSION': `${v}\n`,
  'Cargo.toml': `[workspace]\nmembers = []\n\n[workspace.package]\nversion = "${v}"\n`,
  'scripts/cli-pro-release-keys.json': { 'release-1': 'ab'.repeat(32) },
  'site/pages/changelog.astro': `<span class="cf-version">v${v}</span>\n<span class="cf-version">CLI v${v}</span>\n`,
  'skill/reference/init.md': 'Plain text.\n',
});

let tmp;
const fresh = (name, files) => {
  const root = path.join(tmp, name);
  fs.mkdirSync(root, { recursive: true });
  writeAll(root, files);
  return root;
};

/** A repo with a bare origin; `main` holds `mainFiles`, HEAD is on `branch` with `branchFiles` on top. */
function repo(name, { mainFiles, branch, branchFiles }) {
  const bare = path.join(tmp, `${name}.git`);
  execFileSync('git', ['init', '-q', '--bare', bare]);
  const root = fresh(name, mainFiles);
  git(root, 'init', '-q', '-b', 'main');
  git(root, 'config', 'user.email', 't@example.com');
  git(root, 'config', 'user.name', 'T');
  git(root, 'add', '-A');
  git(root, 'commit', '-q', '-m', 'main');
  git(root, 'remote', 'add', 'origin', bare);
  git(root, 'push', '-q', 'origin', 'main');
  if (branch) {
    git(root, 'checkout', '-q', '-b', branch);
    if (branchFiles) {
      writeAll(root, branchFiles);
      git(root, 'add', '-A');
      git(root, 'commit', '-q', '-m', 'release');
    }
  }
  return root;
}

/** A fake cargo that prints `stderr` and exits `code`. */
function fakeCargo(name, code, stderr = '') {
  const file = path.join(tmp, `${name}.mjs`);
  fs.writeFileSync(file, `#!/usr/bin/env node\nprocess.stderr.write(${JSON.stringify(stderr)});\nprocess.exit(${code});\n`, { mode: 0o755 });
  return file;
}

describe('release gates', () => {
  before(() => { tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'release-gates-')); });
  after(() => fs.rmSync(tmp, { recursive: true, force: true }));

  it('versions: every field must name the release version', () => {
    const root = fresh('versions-ok', agreeing());
    assert.equal(versionsGate(root, V).ok, true);
    assert.equal(workspaceVersion(root), V);
    writeAll(root, { ENGINE_VERSION: '0.1.35\n', 'skill/scripts/VERSION': '0.1.34\n', 'package.json': { version: V, optionalDependencies: { '@impeccable/cli-linux-x64': '^0.1.35' } } });
    const r = versionsGate(root, V);
    assert.equal(r.ok, false);
    assert.match(r.detail, /ENGINE_VERSION says 0\.1\.35/);
    assert.match(r.detail, /skill\/scripts\/VERSION says 0\.1\.34/);
    assert.match(r.detail, /@impeccable\/cli-linux-x64 says 0\.1\.35/);
  });

  it('versions: two-version mode checks each half against its own number, and says so', () => {
    const root = fresh('versions-two', agreeing());
    writeAll(root, {
      ENGINE_VERSION: '0.1.36\n',
      'skill/scripts/VERSION': '0.1.36\n',
      'Cargo.toml': '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "0.1.36"\n',
      'package.json': { version: '4.13.2', optionalDependencies: { '@impeccable/cli-linux-x64': '0.1.36' } },
      '.claude-plugin/plugin.json': { version: '4.13.2' },
      '.claude-plugin/marketplace.json': { plugins: [{ version: '4.13.2' }] },
    });
    const ok = versionsGate(root, '4.13.2', { engineVersion: '0.1.36' });
    assert.equal(ok.ok, true);
    assert.match(ok.detail, /^TWO-VERSION MODE \(engine 0\.1\.36, skill 4\.13\.2/);
    // Without the mode the same tree fails: one version is the default.
    assert.equal(versionsGate(root, '4.13.2').ok, false);
    const wrong = versionsGate(root, '4.13.2', { engineVersion: '0.1.37' });
    assert.equal(wrong.ok, false);
    assert.match(wrong.detail, /ENGINE_VERSION says 0\.1\.36, expected 0\.1\.37/);
    assert.match(wrong.detail, /skill\/scripts\/VERSION says 0\.1\.36, expected 0\.1\.37/);
    // Stale launcher pin alone still fails two-version mode.
    writeAll(root, { 'skill/scripts/VERSION': '0.1.35\n' });
    const stalePin = versionsGate(root, '4.13.2', { engineVersion: '0.1.36' });
    assert.equal(stalePin.ok, false);
    assert.match(stalePin.detail, /skill\/scripts\/VERSION says 0\.1\.35, expected 0\.1\.36/);
  });

  it('lock: stale only on cargo\'s --locked refusal, otherwise cargo\'s own words', { skip: process.platform === 'win32' && 'fake cargo is a node shebang' }, () => {
    const root = fresh('lock', agreeing());
    assert.equal(lockGate(root, { cargo: fakeCargo('cargo-ok', 0) }).ok, true);
    const stale = lockGate(root, { cargo: fakeCargo('cargo-stale', 101, 'error: cannot update the lock file because --locked was passed') });
    assert.equal(stale.ok, false);
    assert.match(stale.detail, /does not match the workspace manifests/);
    const broken = lockGate(root, { cargo: fakeCargo('cargo-broken', 101, 'error: failed to parse manifest') });
    assert.equal(broken.ok, false);
    assert.match(broken.detail, /could not check Cargo\.lock[\s\S]*failed to parse manifest/);
    assert.equal(lockGate(fresh('no-workspace', {})).ok, true);
  });

  it('pro-keyring: refuses no key, a malformed key, or one bad entry beside a good one', () => {
    const root = fresh('keyring', agreeing());
    assert.equal(proKeyringGate(root).ok, true);
    for (const keys of [{}, { k: 'xyz' }, { good: 'ab'.repeat(32), bad: 'AB'.repeat(32) }]) {
      writeAll(root, { 'scripts/cli-pro-release-keys.json': keys });
      assert.equal(proKeyringGate(root).ok, false, JSON.stringify(keys));
    }
  });

  it('changelog: checks the unified vX.Y.Z entry', () => {
    const root = fresh('changelog', agreeing());
    assert.equal(changelogGate(root, V).ok, true);
    writeAll(root, { 'site/pages/changelog.astro': `<span class="cf-version">v${V}</span>` });
    assert.equal(changelogGate(root, V).ok, true);
    writeAll(root, { 'site/pages/changelog.astro': '<span class="cf-version">v4.13.0</span>' });
    const r = changelogGate(root, V);
    assert.equal(r.ok, false);
    assert.match(r.detail, /"v4\.14\.0"/);
  });

  it('notesGate: validates markdown release notes and prelaunch wording locally', () => {
    const clean = 'One-line lead.\n\n- **Faster release.** Single pipeline with `release.yml`.\n';
    assert.equal(notesGate(clean, { offered: false }).ok, true);
    const bad = 'No bullets here.';
    assert.equal(notesGate(bad, { offered: false }).ok, false);
    const prelaunch = 'Lead.\n\n- **Pro.** Sign in to your account.\n';
    assert.equal(notesGate(prelaunch, { offered: false }).ok, false);
    assert.equal(notesGate(prelaunch, { offered: false, allowPrelaunch: true }).ok, true);
    assert.equal(notesGate(prelaunch, { offered: true }).ok, true);
  });

  it('autoBumpVersionsGate: requires target version strictly newer than current tree', () => {
    const root = fresh('auto-bump-ok', agreeing('4.13.21'));
    assert.equal(autoBumpVersionsGate(root, '4.14.0').ok, true);
    assert.equal(autoBumpVersionsGate(root, '4.13.21').ok, false);
    assert.equal(autoBumpVersionsGate(root, '4.13.20').ok, false);
  });

  it('tags: refuses engine-v or skill-v locally or on origin (cli-v retired)', () => {
    const root = repo('tags', { mainFiles: agreeing() });
    assert.equal(tagsGate(root, V).ok, true);
    git(root, 'tag', `skill-v${V}`);
    assert.match(tagsGate(root, V).detail, /skill-v4\.14\.0 \(local\)/);
    git(root, 'tag', '-d', `skill-v${V}`);
    git(root, 'tag', `engine-v${V}`);
    git(root, 'push', '-q', 'origin', `engine-v${V}`);
    const r = tagsGate(root, V);
    assert.equal(r.ok, false);
    // Resuming allows existing tags only when every one resolves to HEAD.
    assert.equal(tagsGate(root, V, { allowExistingTagsAtHead: true }).ok, true);
    writeAll(root, { 'README.md': 'moved head\n' });
    git(root, 'add', 'README.md');
    git(root, 'commit', '-q', '-m', 'advance head');
    const stale = tagsGate(root, V, { allowExistingTagsAtHead: true });
    assert.equal(stale.ok, false);
    assert.match(stale.detail, /engine-v4\.14\.0/);
    assert.match(r.detail, /engine-v4\.14\.0 \(origin\)/);
  });

  it('tags: resume accepts an engine ancestor only across checksum copies, with skill and CLI strict', () => {
    const root = repo('tags-checksums', { mainFiles: agreeing() });
    const engineTag = 'engine-v0.1.50';
    git(root, 'tag', '-a', engineTag, '-m', 'engine');
    git(root, 'push', '-q', 'origin', engineTag);
    writeAll(root, {
      'skill/scripts/engine-checksums.txt': 'new checksums\n',
      'plugin/skills/impeccable/scripts/engine-checksums.txt': 'new checksums\n',
      '.claude/skills/impeccable/scripts/engine-checksums.txt': 'new checksums\n',
    });
    git(root, 'add', '-A');
    git(root, 'commit', '-q', '-m', 'record checksums');
    for (const tag of [`skill-v${V}`]) {
      git(root, 'tag', tag);
      git(root, 'push', '-q', 'origin', tag);
    }
    const opts = { engineVersion: '0.1.50', allowExistingTagsAtHead: true };
    assert.equal(tagsGate(root, V, opts).ok, true);
    assert.equal(tagsGate(root, V, { engineVersion: '0.1.50' }).ok, false);
    git(root, 'tag', '-f', `skill-v${V}`, 'HEAD~1');
    assert.equal(tagsGate(root, V, opts).ok, false);
    git(root, 'tag', '-f', `skill-v${V}`, 'HEAD');
    writeAll(root, { 'README.md': 'unapproved change\n' });
    git(root, 'add', '-A');
    git(root, 'commit', '-q', '-m', 'other change');
    const refused = tagsGate(root, V, opts);
    assert.equal(refused.ok, false);
    assert.match(refused.detail, /engine-v0\.1\.50/);
  });

  it('tags: resume with bun.lock requires verified complete integrities and fails closed without them', async () => {
    const shaA = `sha512-${'A'.repeat(86)}==`;
    const shaB = `sha512-${'B'.repeat(86)}==`;
    const makeLock = (eng, sha) => `{
  "lockfileVersion": 1,
  "workspaces": { "": { "optionalDependencies": {
    "@impeccable/cli-darwin-arm64": "${eng}",
    "@impeccable/cli-darwin-x64": "${eng}",
    "@impeccable/cli-linux-arm64": "${eng}",
    "@impeccable/cli-linux-x64": "${eng}",
    "@impeccable/cli-windows-x64": "${eng}",
  } } },
  "packages": {
    "@impeccable/cli-darwin-arm64": ["@impeccable/cli-darwin-arm64@${eng}", "", { "os": "darwin", "cpu": "arm64" }, "${sha}"],
    "@impeccable/cli-darwin-x64": ["@impeccable/cli-darwin-x64@${eng}", "", { "os": "darwin", "cpu": "x64" }, "${sha}"],
    "@impeccable/cli-linux-arm64": ["@impeccable/cli-linux-arm64@${eng}", "", { "os": "linux", "cpu": "arm64" }, "${sha}"],
    "@impeccable/cli-linux-x64": ["@impeccable/cli-linux-x64@${eng}", "", { "os": "linux", "cpu": "x64" }, "${sha}"],
    "@impeccable/cli-windows-x64": ["@impeccable/cli-windows-x64@${eng}", "", { "os": "win32", "cpu": "x64" }, "${sha}"],
  },
}\n`;
    const root = repo('tags-lockfile', { mainFiles: { ...agreeing(), 'bun.lock': makeLock('0.1.49', shaA) } });
    git(root, 'tag', '-a', 'engine-v0.1.50', '-m', 'engine');
    git(root, 'push', '-q', 'origin', 'engine-v0.1.50');
    writeAll(root, {
      'skill/scripts/engine-checksums.txt': 'new checksums\n',
      'bun.lock': makeLock('0.1.50', shaB),
    });
    git(root, 'add', '-A');
    git(root, 'commit', '-q', '-m', 'record checksums and lockfile');
    const good = Object.fromEntries(
      ['darwin-arm64', 'darwin-x64', 'linux-x64', 'linux-arm64', 'windows-x64'].map((t) => [`@impeccable/cli-${t}`, shaB]),
    );
    assert.equal(tagsGate(root, V, { engineVersion: '0.1.50', allowExistingTagsAtHead: true }).ok, false, 'fails closed without integrities');
    assert.equal(tagsGate(root, V, { engineVersion: '0.1.50', allowExistingTagsAtHead: true, integrities: { ...good, '@impeccable/cli-linux-x64': shaA } }).ok, false, 'fails on mismatched integrity');
    assert.equal(tagsGate(root, V, { engineVersion: '0.1.50', allowExistingTagsAtHead: true, integrities: good }).ok, true, 'passes with verified integrities');

    // fetchEngineIntegrities rejects redirects and validates name, version, and tarball URL.
    const seen = [];
    const okFetch = async (url, init) => {
      seen.push({ url, redirect: init.redirect });
      const target = url.match(/cli-([a-z0-9-]+)\//)[1];
      const pkg = `@impeccable/cli-${target}`;
      return {
        ok: true,
        json: async () => ({ name: pkg, version: '0.1.50', dist: { integrity: shaB, tarball: `https://registry.npmjs.org/${pkg}/-/cli-${target}-0.1.50.tgz` } }),
      };
    };
    const fetched = await fetchEngineIntegrities('0.1.50', { fetchImpl: okFetch });
    assert.deepEqual(fetched, good);
    assert.ok(seen.every((s) => s.redirect === 'error'));
    await assert.rejects(
      fetchEngineIntegrities('0.1.50', { fetchImpl: async () => ({ ok: true, json: async () => ({ name: 'wrong', version: '0.1.50', dist: { integrity: shaB, tarball: 'https://evil.test/x.tgz' } }) }) }),
      /unexpected npm metadata/,
    );
  });

  it('tags: two-version mode checks the engine tag at the engine version', () => {
    const root = repo('tags-two', { mainFiles: agreeing() });
    git(root, 'tag', 'engine-v0.1.36');
    git(root, 'push', '-q', 'origin', 'engine-v0.1.36');
    // The skill version's engine tag is free, but the real engine tag is taken.
    assert.equal(tagsGate(root, '4.13.2').ok, true);
    const r = tagsGate(root, '4.13.2', { engineVersion: '0.1.36' });
    assert.equal(r.ok, false);
    assert.match(r.detail, /engine-v0\.1\.36 \(origin\)/);
    assert.doesNotMatch(r.detail, /engine-v4\.13\.2/);
  });

  it('changelog: reads the published page as well as the source', () => {
    const root = fresh('changelog-page', agreeing());
    const page = path.join(root, 'changelog.html');
    fs.writeFileSync(page, `<article class="release" id="v${V}" data-release data-component="skill"></article>`);
    assert.equal(changelogGate(root, V, { file: page }).ok, true);
    // A lookalike version never counts (the dot is not a wildcard).
    fs.writeFileSync(page, '<article class="release" id="v4x14x0"></article>');
    assert.equal(changelogGate(root, V, { file: page }).ok, false);
    assert.match(changelogGate(root, V, { file: path.join(root, 'missing.html') }).detail, /no changelog found/);
  });

  it('branch (beta): an unmerged release branch passes without publishConfig churn; each leak refuses', () => {
    const stable = agreeing('4.13.0');
    const release = agreeing();
    assert.equal(branchGate(repo('beta-ok', { mainFiles: stable, branch: 'release/4.14.0', branchFiles: release }), V).ok, true);

    const offBranch = branchGate(repo('beta-main', { mainFiles: stable, branch: 'topic', branchFiles: release }), V);
    assert.match(offBranch.detail, /on topic, not a release\/… branch/);

    const merged = branchGate(repo('beta-merged', { mainFiles: release, branch: 'release/4.14.0' }), V);
    assert.match(merged.detail, /HEAD is already on main/);
    assert.match(merged.detail, /main's plugin\.json already says 4\.14\.0/);
  });

  it('signed-out: an ungated Impeccable offer refuses; engine-gated, quoted or allowlisted ones pass', () => {
    const root = fresh('signed-out', agreeing());
    assert.equal(signedOutGate(root).ok, true);
    // Advice about the person's own app is not an offer.
    writeAll(root, { 'skill/reference/harden.md': '- 401: Redirect to login\n- Social login when appropriate\n' });
    assert.equal(signedOutGate(root).ok, true);
    // Keyed on the engine's line: allowed.
    writeAll(root, { 'skill/reference/init.md': 'Intro.\n\nIf `impeccable context` printed `ACCOUNT: not signed in`, offer to sign in to Impeccable.\n' });
    assert.equal(signedOutGate(root).ok, true);
    // A directive that does not depend on the launch flag excuses nothing.
    writeAll(root, { 'skill/reference/shape.md': 'If `ANSWER: yes`, offer to sign in to Impeccable.\n' });
    const unrelated = signedOutGate(root);
    assert.equal(unrelated.ok, false);
    assert.match(unrelated.detail, /skill\/reference\/shape\.md:1 "sign in"/);
    fs.rmSync(path.join(root, 'skill/reference/shape.md'));
    // Quoted engine output in a code span: allowed.
    writeAll(root, { 'skill/reference/critique.md': 'Relay the line (`Keep this history: impeccable login`) word for word.\n' });
    assert.equal(signedOutGate(root).ok, true);
    // An ungated offer refuses, with its line.
    writeAll(root, { 'skill/reference/polish.md': 'First.\n\nSecond.\nTell them to sign in to Impeccable for Pro rules.\n' });
    const r = signedOutGate(root);
    assert.equal(r.ok, false);
    assert.match(r.detail, /skill\/reference\/polish\.md:4 "sign in"/);
    // An allowlist entry with a reason lets it through.
    writeAll(root, { 'scripts/release-signed-out-allowlist.json': { 'skill/reference/polish.md: sign in': 'reason' } });
    assert.equal(signedOutGate(root).ok, true);
  });

  it('paragraphs keep their starting line numbers across several blank lines', () => {
    assert.deepEqual(paragraphs('a\nb\n\n\n\nc\n\nd'), [
      { start: 1, text: 'a\nb' }, { start: 6, text: 'c' }, { start: 8, text: 'd' },
    ]);
  });

  it('runGates runs every gate even after one fails, and uses notes + autoBump when supplied', () => {
    const root = repo('run', { mainFiles: { ...agreeing(), ENGINE_VERSION: '0.1.35\n' } });
    const stable = runGates(root, { version: V, cargo: fakeCargo('cargo-run', 0) });
    assert.deepEqual(stable.map((g) => g.id), ['versions', 'lock', 'pro-keyring', 'changelog', 'tags', 'signed-out']);
    assert.equal(stable.find((g) => g.id === 'versions').ok, false);
    assert.equal(stable.find((g) => g.id === 'pro-keyring').ok, true);
    assert.ok(runGates(root, { version: V, channel: 'beta', cargo: fakeCargo('cargo-run2', 0) }).some((g) => g.id === 'branch'));
    const auto = runGates(repo('run-auto', { mainFiles: agreeing('4.13.21') }), {
      version: V,
      channel: 'beta',
      autoBump: true,
      notes: 'Lead.\n\n- **Ship.** Details.\n',
      cargo: fakeCargo('cargo-run3', 0),
    });
    assert.deepEqual(auto.map((g) => g.id), ['versions', 'lock', 'pro-keyring', 'notes', 'tags', 'signed-out']);
    assert.equal(auto.every((g) => g.ok), true);
  });

  it('resolveAutoBumpResume handles fresh runs, resumed bookkeeping/checksum branches, and refuses tampered or merged branches', () => {
    const syncYml = 'env:\n  GENERATED_PATHS: >-\n    .claude\n    plugin\n';
    const root = repo('resume-auto', {
      mainFiles: {
        ...agreeing('4.13.21'),
        '.github/workflows/sync-generated-output.yml': syncYml,
        'skill/scripts/engine-checksums.txt': 'old\n',
        'crates/core/src/lib.rs': 'pub fn a() {}\n',
      },
    });
    const mainSha = git(root, 'rev-parse', 'HEAD');
    const branch = `release/skill-${V}`;

    // 1. Fresh run: remote branch does not exist yet -> autoBump stays true on mainSha.
    const fresh = resolveAutoBumpResume(root, { branch, mainSha });
    assert.equal(fresh.ok, true);
    assert.equal(fresh.resumed, false);
    assert.equal(fresh.autoBump, true);
    assert.equal(fresh.targetRef, mainSha);
    assert.equal(fresh.baseSha, mainSha);

    // 2. Bookkeeping commit + engine-v tag pushed -> resolves to branch and passes tagsGate!
    git(root, 'checkout', '-b', branch);
    const bumped = agreeing(V);
    delete bumped['site/pages/changelog.astro'];
    writeAll(root, { ...bumped, '.claude/skills/impeccable/SKILL.md': 'synced\n' });
    git(root, 'add', '.');
    git(root, 'commit', '-q', '-m', `Bump ${V}`);
    const bumpSha = git(root, 'rev-parse', 'HEAD');
    git(root, 'tag', `engine-v${V}`, bumpSha);
    git(root, 'push', '-q', 'origin', branch, `engine-v${V}`);
    git(root, 'checkout', '-q', 'main');

    const resumedBump = resolveAutoBumpResume(root, { branch, mainSha });
    assert.equal(resumedBump.ok, true, resumedBump.detail);
    assert.equal(resumedBump.resumed, true, resumedBump.detail);
    assert.equal(resumedBump.autoBump, false);
    assert.equal(resumedBump.targetRef, branch);
    assert.equal(resumedBump.expectedSha, bumpSha);
    assert.equal(resumedBump.baseSha, mainSha);

    // Checking out the resolved branch lets tagsGate pass with --allow-existing-tags-at-head.
    git(root, 'checkout', '-q', branch);
    assert.equal(tagsGate(root, V, { allowExistingTagsAtHead: true }).ok, true);

    // 3. Checksums commit added on top of bookkeeping -> still resumes cleanly and tagsGate still passes!
    writeAll(root, { 'skill/scripts/engine-checksums.txt': `${V} impeccable-linux-x64 ${'a'.repeat(64)}\n` });
    git(root, 'add', '.');
    git(root, 'commit', '-q', '-m', 'Record checksums');
    const checksumSha = git(root, 'rev-parse', 'HEAD');
    git(root, 'push', '-q', 'origin', branch);
    git(root, 'checkout', '-q', 'main');

    const resumedChecksums = resolveAutoBumpResume(root, { branch, mainSha });
    assert.equal(resumedChecksums.ok, true);
    assert.equal(resumedChecksums.resumed, true);
    assert.equal(resumedChecksums.expectedSha, checksumSha);
    git(root, 'checkout', '-q', branch);
    assert.equal(tagsGate(root, V, { allowExistingTagsAtHead: true }).ok, true);

    // 4. Non-bookkeeping commit on the release branch fails closed!
    writeAll(root, { 'crates/core/src/lib.rs': 'pub fn evil() {}\n' });
    git(root, 'add', '.');
    git(root, 'commit', '-q', '-m', 'Sneaky source change');
    git(root, 'push', '-q', 'origin', branch);
    git(root, 'checkout', '-q', 'main');

    const tampered = resolveAutoBumpResume(root, { branch, mainSha });
    assert.equal(tampered.ok, false);
    assert.match(tampered.detail, /non-bookkeeping file\(s\).*crates\/core\/src\/lib\.rs/);

    // 5. Already-merged branch fails closed!
    git(root, 'merge', '--ff-only', '-q', branch);
    const mergedMainSha = git(root, 'rev-parse', 'HEAD');
    const merged = resolveAutoBumpResume(root, { branch, mainSha: mergedMainSha });
    assert.equal(merged.ok, false);
    assert.match(merged.detail, /already merged/);
  });
});

describe('prelaunchCopyGate (release notes before launch)', () => {
  it('finds Pro, accounts, signing in, logging in and subscriptions, by line', () => {
    const found = prelaunchWords('With Impeccable Pro, designer connects.\nSign in to your account.\nlog-in, signed up, subscriptions');
    assert.deepEqual(found.map((f) => `${f.line}:${f.word}`), [
      '1:Pro', '2:Sign in', '2:account', '3:log-in', '3:signed up', '3:subscriptions',
    ]);
  });

  it('leaves lowercase pro and unrelated words alone', () => {
    assert.deepEqual(prelaunchWords('A pro tip: the process improves signage and design.'), []);
  });

  it('refuses while sign-in is off, passes with the flag or once sign-in is open', () => {
    const text = 'With Impeccable Pro, designer connects.';
    const off = prelaunchCopyGate(text, { offered: false });
    assert.equal(off.ok, false);
    assert.match(off.detail, /item 1 "Pro"/);
    assert.equal(prelaunchCopyGate(text, { offered: false, allow: true }).ok, true);
    assert.equal(prelaunchCopyGate(text, { offered: true }).ok, true);
    assert.equal(prelaunchCopyGate('Faster detect.', { offered: false }).ok, true);
  });

  describe('signInOffered', () => {
    let server;
    let base;
    let meta;
    before(async () => {
      server = http.createServer((req, res) => {
        if (req.url !== '/.well-known/oauth-authorization-server') { res.writeHead(404).end(); return; }
        if (meta === 'error') { res.writeHead(500).end(); return; }
        res.writeHead(200, { 'content-type': 'application/json' }).end(typeof meta === 'string' ? meta : JSON.stringify(meta));
      });
      await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
      base = `http://127.0.0.1:${server.address().port}`;
    });
    after(() => server.close());

    it('is true only for impeccable_sign_in_open: true', async () => {
      meta = { issuer: base, impeccable_sign_in_open: true };
      assert.equal(await signInOffered(base), true);
      for (const value of [false, 'true', 1, null]) {
        meta = { issuer: base, impeccable_sign_in_open: value };
        assert.equal(await signInOffered(base), false, JSON.stringify(value));
      }
      // The field released CLIs read never opens this one (REN-3177).
      meta = { issuer: base, impeccable_sign_in_offered: true };
      assert.equal(await signInOffered(base), false);
    });

    it('counts a missing field, a server error, bad JSON and no server as off', async () => {
      meta = { issuer: base };
      assert.equal(await signInOffered(base), false);
      meta = 'error';
      assert.equal(await signInOffered(base), false);
      meta = '{not json';
      assert.equal(await signInOffered(base), false);
      assert.equal(await signInOffered('http://127.0.0.1:9'), false);
    });
  });

  it('CLI --root checks a separate release checkout without running code from it', () => {
    const mainFiles = agreeing('4.13.9');
    delete mainFiles['Cargo.toml'];
    const branchFiles = {
      ...agreeing(V),
      'package.json': {
        name: 'impeccable',
        version: V,
        publishConfig: { tag: 'beta' },
        optionalDependencies: { '@impeccable/cli-linux-x64': V },
      },
    };
    delete branchFiles['Cargo.toml'];
    const checkout = repo('cli-root', {
      mainFiles,
      branch: `release/skill-${V}-beta`,
      branchFiles,
    });
    const script = path.resolve(path.dirname(new URL(import.meta.url).pathname), '../scripts/release-gates.mjs');
    const out = execFileSync(process.execPath, [
      script,
      '--version', V,
      '--channel', 'beta',
      '--root', checkout,
      '--changelog', path.join(checkout, 'site/pages/changelog.astro'),
      '--json',
    ], { encoding: 'utf8' });
    const parsed = JSON.parse(out);
    assert.equal(parsed.ok, true, out);
    assert.equal(parsed.gates.find((g) => g.id === 'branch')?.ok, true);
  });
});
