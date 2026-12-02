import { describe, expect, test } from 'bun:test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { slugFor, skillPaths } from '../scripts/try-branch.mjs';

describe('try-branch', () => {
  test('slugs keep branch names readable and folder-safe', () => {
    expect(slugFor('main')).toBe('main');
    expect(slugFor('channel/beta-engine')).toBe('channel-beta-engine');
    expect(slugFor('/weird name/')).toBe('weird-name');
    expect(() => slugFor('///')).toThrow();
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
      expect(skillPaths(root)).toEqual(['.agents/skills/impeccable', '.claude/skills/impeccable', 'workspace/custom-skills/impeccable']);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });
});
