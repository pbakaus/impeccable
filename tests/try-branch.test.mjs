import { describe, test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { slugFor, skillPaths, selectProviderDirs, gitRoot, commandFiles, writeTryBin } from '../scripts/try-branch.mjs';

describe('try-branch', () => {
  test('the branch engine runs with the scratch home as every agent config root', { skip: process.platform === 'win32' }, () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'try-branch-'));
    const engine = path.join(root, 'engine');
    fs.writeFileSync(engine, '#!/bin/sh\nprintf "%s|%s|%s|%s|%s|%s|%s" "$HOME" "$USERPROFILE" "$CODEX_HOME" "$CLAUDE_CONFIG_DIR" "$COPILOT_HOME" "$XDG_CONFIG_HOME" "$*"\n', { mode: 0o755 });
    const home = path.join(root, "it's home");
    const out = execFileSync(writeTryBin(root, engine, home), ['login', '--no-browser'], {
      encoding: 'utf8',
      env: { PATH: process.env.PATH, HOME: os.homedir(), CODEX_HOME: path.join(os.homedir(), '.codex'), CLAUDE_CONFIG_DIR: path.join(os.homedir(), '.claude'), COPILOT_HOME: path.join(os.homedir(), '.copilot') },
    });
    assert.equal(out, [home, home, path.join(home, '.codex'), path.join(home, '.claude'), path.join(home, '.copilot'), path.join(home, '.config'), 'login --no-browser'].join('|'));
  });

  test('slugs keep branch names readable and folder-safe', () => {
    assert.equal(slugFor('main'), 'main');
    assert.equal(slugFor('channel/beta-engine'), 'channel-beta-engine');
    assert.equal(slugFor('/weird name/'), 'weird-name');
    assert.throws(() => slugFor('///'));
    // A dot-only name would point at the try root or its parent, which --undo deletes.
    for (const bad of ['..', '.', '...', '/../', '']) assert.throws(() => slugFor(bad), bad);
    assert.equal(slugFor('..hidden'), 'hidden');
  });

  test('skillPaths lists the skill folders link creates, not their contents', () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'try-branch-'));
    try {
      for (const rel of ['.claude/skills/impeccable', '.agents/skills/impeccable', 'workspace/custom-skills/impeccable']) {
        fs.mkdirSync(path.join(root, rel, 'reference'), { recursive: true });
        fs.writeFileSync(path.join(root, rel, 'SKILL.md'), '---\n---\n');
        fs.writeFileSync(path.join(root, rel, 'reference', 'SKILL.md'), 'nested, never a separate link');
      }
      fs.writeFileSync(path.join(root, 'README.txt'), 'x');
      assert.deepEqual(skillPaths(root), ['.agents/skills/impeccable', '.claude/skills/impeccable', 'workspace/custom-skills/impeccable']);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  test('providers: asked for, else the project\'s own folders, else Claude; Muse refused', () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'try-branch-'));
    try {
      assert.deepEqual(selectProviderDirs(null, root), ['.claude']);
      fs.mkdirSync(path.join(root, '.cursor'));
      fs.mkdirSync(path.join(root, '.agents'));
      assert.deepEqual(selectProviderDirs(null, root).sort(), ['.agents', '.cursor']);
      assert.deepEqual(selectProviderDirs('claude, codex,replit', root), ['.claude', '.agents']);
      assert.deepEqual(selectProviderDirs('.opencode', root), ['.opencode']);
      assert.throws(() => selectProviderDirs('muse', root), /Muse/);
      assert.throws(() => selectProviderDirs('nope', root), /unknown provider/);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  test('gitRoot finds the folder link will use, and commandFiles the copies it makes', () => {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'try-branch-'));
    try {
      fs.mkdirSync(path.join(root, '.git'));
      fs.mkdirSync(path.join(root, 'apps/web'), { recursive: true });
      assert.equal(gitRoot(path.join(root, 'apps/web')), root);
      fs.mkdirSync(path.join(root, 'u/.opencode/commands'), { recursive: true });
      fs.writeFileSync(path.join(root, 'u/.opencode/commands/impeccable.md'), 'x');
      assert.deepEqual(commandFiles(path.join(root, 'u'), ['.opencode', '.claude']), ['.opencode/commands/impeccable.md']);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});
