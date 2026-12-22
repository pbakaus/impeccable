/**
 * scripts/lib/archive-patch.mjs against real tools: a zip made by the build's
 * own zip.js (archiver) and a tarball made by `npm pack`, patched, then read
 * back by system unzip and tar. The replaced file changes; every other entry,
 * including the launcher's executable mode, stays as built.
 */
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createProviderZip } from '../scripts/lib/zip.js';
import { patchZip, patchTgz, patchTgzMode, tgzEntries, zipEntries, readZipEntry } from '../scripts/lib/archive-patch.mjs';

const has = (cmd) => {
  try {
    execFileSync(cmd, ['--help'], { stdio: 'ignore' });
    return true;
  } catch (e) {
    return e.code !== 'ENOENT';
  }
};
const posix = process.platform !== 'win32';
let tmp;

function tree(root) {
  const write = (rel, body, mode) => {
    fs.mkdirSync(path.dirname(path.join(root, rel)), { recursive: true });
    fs.writeFileSync(path.join(root, rel), body);
    if (mode) fs.chmodSync(path.join(root, rel), mode);
  };
  write('.claude/skills/impeccable/scripts/impeccable', '#!/bin/sh\necho hi\n', 0o755);
  write('.claude/skills/impeccable/scripts/engine-checksums.txt', 'old claude\n');
  write('.agents/skills/impeccable/scripts/engine-checksums.txt', 'old agents\n');
  write('.claude/skills/impeccable/SKILL.md', '# Impeccable\n'.repeat(200));
}

describe('archive patching', () => {
  before(() => { tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'archive-patch-')); });
  after(() => fs.rmSync(tmp, { recursive: true, force: true }));

  it('zip: replaces every match, keeps every other entry and the launcher mode', { skip: !posix && 'Unix modes' }, async () => {
    const dist = path.join(tmp, 'dist');
    tree(path.join(dist, 'universal'));
    await createProviderZip(path.join(dist, 'universal'), dist, 'universal');
    const before = fs.readFileSync(path.join(dist, 'universal.zip'));
    const { zip, replaced } = patchZip(before, (n) => n.endsWith('/engine-checksums.txt'), 'NEW\n');
    assert.deepEqual(replaced.sort(), ['.agents/skills/impeccable/scripts/engine-checksums.txt', '.claude/skills/impeccable/scripts/engine-checksums.txt']);
    assert.equal(readZipEntry(zip, '.claude/skills/impeccable/scripts/engine-checksums.txt').toString(), 'NEW\n');
    assert.equal(readZipEntry(zip, '.claude/skills/impeccable/SKILL.md').toString(), '# Impeccable\n'.repeat(200));
    const modes = Object.fromEntries(zipEntries(zip).map((e) => [e.name, e.mode]));
    assert.equal(modes['.claude/skills/impeccable/scripts/impeccable'], 0o755);
    assert.deepEqual(zipEntries(zip).map((e) => e.name), zipEntries(before).map((e) => e.name));
    assert.throws(() => patchZip(before, () => false, 'x'), /nothing to patch/);
    if (has('unzip')) {
      const out = path.join(tmp, 'patched.zip');
      fs.writeFileSync(out, zip);
      execFileSync('unzip', ['-tq', out]);
      assert.equal(execFileSync('unzip', ['-p', out, '.agents/skills/impeccable/scripts/engine-checksums.txt'], { encoding: 'utf8' }), 'NEW\n');
      const x = path.join(tmp, 'x');
      execFileSync('unzip', ['-q', out, '-d', x]);
      assert.equal(fs.statSync(path.join(x, '.claude/skills/impeccable/scripts/impeccable')).mode & 0o777, 0o755);
    }
  });

  it('tgz: npm pack output keeps every other file and mode, and tar reads the patch', { skip: (!posix || !has('tar')) && 'needs tar and Unix modes' }, () => {
    const pkg = path.join(tmp, 'pkg');
    fs.mkdirSync(path.join(pkg, 'skill/scripts'), { recursive: true });
    fs.mkdirSync(path.join(pkg, 'bin'), { recursive: true });
    fs.writeFileSync(path.join(pkg, 'package.json'), JSON.stringify({ name: 'patch-fixture', version: '1.0.0', files: ['bin', 'skill/scripts'] }));
    fs.writeFileSync(path.join(pkg, 'bin/cli.js'), '#!/usr/bin/env node\n');
    fs.chmodSync(path.join(pkg, 'bin/cli.js'), 0o755);
    fs.writeFileSync(path.join(pkg, 'skill/scripts/engine-checksums.txt'), 'old\n');
    const name = execFileSync('npm', ['pack', '--silent', '--pack-destination', tmp], { cwd: pkg, encoding: 'utf8' }).trim().split('\n').pop();
    const before = fs.readFileSync(path.join(tmp, name));
    const text = 'four point fourteen checksums, longer than the old file\n';
    const { tgz, replaced } = patchTgz(before, (n) => n === 'package/skill/scripts/engine-checksums.txt', text);
    assert.deepEqual(replaced, ['package/skill/scripts/engine-checksums.txt']);
    const out = path.join(tmp, 'patched.tgz');
    fs.writeFileSync(out, tgz);
    const x = path.join(tmp, 'tx');
    fs.mkdirSync(x);
    execFileSync('tar', ['-xzf', out, '-C', x]);
    assert.equal(fs.readFileSync(path.join(x, 'package/skill/scripts/engine-checksums.txt'), 'utf8'), text);
    assert.equal(fs.statSync(path.join(x, 'package/bin/cli.js')).mode & 0o777, 0o755);
    assert.equal(JSON.parse(fs.readFileSync(path.join(x, 'package/package.json'), 'utf8')).name, 'patch-fixture');
    assert.throws(() => patchTgz(before, () => false, 'x'), /nothing to patch/);
  });

  it('tgz mode: sets 0755 on a 0644 entry while keeping every other entry and file byte intact', { skip: (!posix || !has('tar')) && 'needs tar and Unix modes' }, () => {
    const pkg = path.join(tmp, 'mode-pkg');
    fs.mkdirSync(path.join(pkg, 'bin'), { recursive: true });
    fs.writeFileSync(path.join(pkg, 'package.json'), JSON.stringify({ name: 'mode-fixture', version: '1.0.0', files: ['bin'] }));
    fs.writeFileSync(path.join(pkg, 'bin/impeccable'), '#!/bin/sh\necho ok\n', { mode: 0o644 });
    const name = execFileSync('npm', ['pack', '--silent', '--pack-destination', tmp], { cwd: pkg, encoding: 'utf8' }).trim().split('\n').pop();
    const before = fs.readFileSync(path.join(tmp, name));
    const beforeModes = Object.fromEntries(tgzEntries(before).map((e) => [e.name, e.mode]));
    assert.equal(beforeModes['package/bin/impeccable'] & 0o777, 0o644);
    const { tgz, patched } = patchTgzMode(before, (n) => n === 'package/bin/impeccable', 0o755);
    assert.deepEqual(patched, ['package/bin/impeccable']);
    const afterModes = Object.fromEntries(tgzEntries(tgz).map((e) => [e.name, e.mode]));
    assert.equal(afterModes['package/bin/impeccable'] & 0o777, 0o755);
    assert.equal(afterModes['package/package.json'], beforeModes['package/package.json']);
    const out = path.join(tmp, 'mode-patched.tgz');
    fs.writeFileSync(out, tgz);
    const x = path.join(tmp, 'mx');
    fs.mkdirSync(x);
    execFileSync('tar', ['-xzf', out, '-C', x]);
    assert.equal(fs.statSync(path.join(x, 'package/bin/impeccable')).mode & 0o777, 0o755);
    assert.equal(fs.readFileSync(path.join(x, 'package/bin/impeccable'), 'utf8'), '#!/bin/sh\necho ok\n');
    assert.throws(() => patchTgzMode(before, () => false, 0o755), /nothing to patch/);
  });
});
