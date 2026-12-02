import { describe, test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { slugFor, skillPaths } from '../scripts/try-branch.mjs';

describe('try-branch', () => {
  test('slugs keep branch names readable and folder-safe', () => {
    assert.equal(slugFor('main'), 'main');
    assert.equal(slugFor('channel/beta-engine'), 'channel-beta-engine');
    assert.equal(slugFor('/weird name/'), 'weird-name');
    assert.throws(() => slugFor('///'));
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
});
