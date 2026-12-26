import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { bumpCargoToml, bumpVersions, exportBookkeeping, isAllowedBookkeepingPath } from '../scripts/release-bump.mjs';

const git = (cwd, ...args) => execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();

describe('release-bump', () => {
  let tmp;
  before(() => { tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'release-bump-')); });
  after(() => fs.rmSync(tmp, { recursive: true, force: true }));

  it('bumpCargoToml updates only [workspace.package].version', () => {
    const beforeToml = [
      '[workspace]',
      'members = ["crates/cli"]',
      '',
      '[workspace.package]',
      'version = "4.13.21"',
      'edition = "2021"',
      '',
      '[workspace.dependencies]',
      'serde = { version = "1.0.0" }',
      '',
    ].join('\n');
    const afterToml = bumpCargoToml(beforeToml, '4.14.0');
    assert.match(afterToml, /\[workspace\.package\]\nversion = "4\.14\.0"/);
    assert.match(afterToml, /serde = \{ version = "1\.0\.0" \}/);
    assert.throws(() => bumpCargoToml('[workspace]\n', '4.14.0'), /no \[workspace\.package\]/);
  });

  it('bumpVersions updates all single-version files and drops legacy beta publishConfig', () => {
    const dir = path.join(tmp, 'repo');
    fs.mkdirSync(path.join(dir, '.claude-plugin'), { recursive: true });
    fs.mkdirSync(path.join(dir, 'skill/scripts'), { recursive: true });
    fs.mkdirSync(path.join(dir, '.claude/skills/impeccable'), { recursive: true });
    fs.mkdirSync(path.join(dir, '.github/workflows'), { recursive: true });
    fs.writeFileSync(path.join(dir, 'ENGINE_VERSION'), '0.1.56\n');
    fs.writeFileSync(path.join(dir, 'skill/scripts/VERSION'), '0.1.56\n');
    fs.writeFileSync(path.join(dir, 'Cargo.toml'), '[workspace]\nmembers = []\n\n[workspace.package]\nversion = "0.1.56"\n');
    fs.writeFileSync(path.join(dir, 'package.json'), `${JSON.stringify({
      name: 'impeccable',
      version: '4.13.21',
      publishConfig: { tag: 'beta' },
      optionalDependencies: { '@impeccable/cli-linux-x64': '0.1.56', other: '1.0.0' },
    }, null, 2)}\n`);
    fs.writeFileSync(path.join(dir, '.claude-plugin/plugin.json'), `${JSON.stringify({ name: 'impeccable', version: '4.13.21' }, null, 2)}\n`);
    fs.writeFileSync(path.join(dir, '.claude-plugin/marketplace.json'), `${JSON.stringify({ plugins: [{ name: 'impeccable', version: '4.13.21' }] }, null, 2)}\n`);
    fs.writeFileSync(path.join(dir, '.claude/skills/impeccable/SKILL.md'), 'old\n');
    fs.writeFileSync(path.join(dir, '.github/workflows/sync-generated-output.yml'), 'env:\n  GENERATED_PATHS: >-\n    .claude\n    plugin\n');

    git(dir, 'init', '-q', '-b', 'main');
    git(dir, 'config', 'user.email', 't@example.com');
    git(dir, 'config', 'user.name', 'T');
    git(dir, 'add', '-A');
    git(dir, 'commit', '-q', '-m', 'base');

    const updated = bumpVersions(dir, '4.14.0');
    assert.deepEqual(updated, [
      'ENGINE_VERSION',
      'skill/scripts/VERSION',
      'Cargo.toml',
      'package.json',
      '.claude-plugin/plugin.json',
      '.claude-plugin/marketplace.json',
    ]);
    assert.equal(fs.readFileSync(path.join(dir, 'ENGINE_VERSION'), 'utf8'), '4.14.0\n');
    assert.equal(fs.readFileSync(path.join(dir, 'skill/scripts/VERSION'), 'utf8'), '4.14.0\n');
    const pkg = JSON.parse(fs.readFileSync(path.join(dir, 'package.json'), 'utf8'));
    assert.equal(pkg.version, '4.14.0');
    assert.equal(pkg.optionalDependencies['@impeccable/cli-linux-x64'], '4.14.0');
    assert.equal(pkg.optionalDependencies.other, '1.0.0');
    assert.equal(pkg.publishConfig, undefined);

    // Export bookkeeping succeeds with generated changes and refuses any non-bookkeeping change.
    fs.writeFileSync(path.join(dir, '.claude/skills/impeccable/SKILL.md'), 'new\n');
    const manifest = exportBookkeeping(dir, { version: '4.14.0' });
    assert.equal(manifest.version, '4.14.0');
    assert.ok(manifest.entries.some((e) => e.path === '.claude/skills/impeccable/SKILL.md'));
    assert.ok(manifest.entries.some((e) => e.path === 'ENGINE_VERSION'));

    fs.writeFileSync(path.join(dir, 'README.md'), 'unexpected\n');
    assert.throws(() => exportBookkeeping(dir, { version: '4.14.0' }), /non-bookkeeping changes: README\.md/);
  });

  it('isAllowedBookkeepingPath rejects traversal and unrelated paths', () => {
    const gen = ['.claude', 'plugin'];
    assert.equal(isAllowedBookkeepingPath('ENGINE_VERSION', gen), true);
    assert.equal(isAllowedBookkeepingPath('.claude/skills/impeccable/SKILL.md', gen), true);
    assert.equal(isAllowedBookkeepingPath('crates/cli/src/main.rs', gen), false);
    assert.equal(isAllowedBookkeepingPath('.claude/../scripts/evil.mjs', gen), false);
    assert.equal(isAllowedBookkeepingPath('/etc/passwd', gen), false);
  });
});
