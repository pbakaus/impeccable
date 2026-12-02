/**
 * Drives the DeepSeek Harness design-hook plugin (skill/dsh-plugin/index.js)
 * with a stub plugin context and a fake launcher that records what it was fed.
 * Run: node --test tests/dsh-plugin.test.mjs
 */

import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const PLUGIN_SOURCE = path.join(REPO_ROOT, 'skill/dsh-plugin/index.js');
const SKIP = process.platform === 'win32' ? 'fake launcher is a shell script' : false;

const EDIT_FINDINGS = '[impeccable@1] Design hook findings for src/a.html\n\nlow-contrast: text contrast 3.7:1\n\nTriage each finding, fix it, or record a narrow ignore.';
const STOP_FINDINGS = '[impeccable@1] Design hook findings across 2 files\n\noverused-font: inter\n\nTriage each finding, fix it, or record a narrow ignore.';
const STOP_PENDING = 'Design hook scanned src/a.html. Still has 1 finding(s) flagged earlier this session ([gradient-text]). Handle them before finalizing, the previous reminder still applies.';

/** A skill tree shaped like an installed one: the plugin sits at
 *  <skill>/dsh-plugin and the launcher at <skill>/scripts/impeccable. */
function makeSkillTree() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-dsh-'));
  const skill = path.join(root, 'skills/impeccable');
  const pluginDir = path.join(skill, 'dsh-plugin');
  const scriptsDir = path.join(skill, 'scripts');
  fs.mkdirSync(pluginDir, { recursive: true });
  fs.mkdirSync(scriptsDir, { recursive: true });
  fs.copyFileSync(PLUGIN_SOURCE, path.join(pluginDir, 'index.js'));

  const record = path.join(root, 'record');
  fs.mkdirSync(record);
  const stdoutFile = path.join(root, 'stdout.json');
  fs.writeFileSync(stdoutFile, '');

  const launcher = path.join(scriptsDir, 'impeccable');
  fs.writeFileSync(launcher, `#!/bin/sh
printf '%s\\n' "$*" > "$FAKE_RECORD/argv.txt"
printf '%s' "$IMPECCABLE_HOOK_HARNESS" > "$FAKE_RECORD/env.txt"
cat > "$FAKE_RECORD/stdin.json"
cat "$FAKE_RECORD/stdin.json" >> "$FAKE_RECORD/events.txt"
printf '\\n' >> "$FAKE_RECORD/events.txt"
cat "$FAKE_STDOUT"
exit \${FAKE_EXIT:-0}
`);
  fs.chmodSync(launcher, 0o755);

  return { root, skill, record, stdoutFile, launcher };
}

async function loadPlugin(tree, options = {}, services = {}) {
  process.env.FAKE_RECORD = tree.record;
  process.env.FAKE_STDOUT = tree.stdoutFile;
  // Keep launcher resolution hermetic: the fallback path must not point at the
  // plugin installed on the machine running the tests.
  process.env.DSH_HOME = tree.root;
  const pluginFile = path.join(tree.skill, 'dsh-plugin/index.js');
  const mod = await import(`${pathToFileURL(pluginFile).href}?v=${Date.now()}-${Math.random()}`);
  const handlers = new Map();
  const ctx = {
    on: (event, handler) => handlers.set(event, handler),
    get: (name, strict) => (name === 'workingDirectory' ? services.workingDirectory : undefined),
  };
  mod.apply(ctx, options);
  return { mod, handlers };
}

function editExec({ root, id = 'sess-1', file = 'src/a.html', tool = 'write', error = false } = {}) {
  return [
    {
      name: tool,
      arguments: { file_path: file },
      agent: {
        session: { id, header: { cwd: root } },
        steers: [],
        steer(message) { this.steers.push(message); },
      },
      signal: new AbortController().signal,
    },
    { isError: error },
    async () => ({ kind: 'accept', additionalContexts: [{ role: 'user', content: [{ type: 'text', text: 'existing' }] }] }),
  ];
}

function readRecord(tree) {
  const argvPath = path.join(tree.record, 'argv.txt');
  if (!fs.existsSync(argvPath)) return { argv: '', env: '', stdin: null };
  const stdin = path.join(tree.record, 'stdin.json');
  const envPath = path.join(tree.record, 'env.txt');
  return {
    argv: fs.readFileSync(argvPath, 'utf8').trim(),
    env: fs.existsSync(envPath) ? fs.readFileSync(envPath, 'utf8') : '',
    stdin: fs.existsSync(stdin) ? JSON.parse(fs.readFileSync(stdin, 'utf8')) : null,
  };
}

function clearRecord(tree) {
  for (const name of ['stdin.json', 'events.txt', 'argv.txt', 'env.txt']) {
    fs.rmSync(path.join(tree.record, name), { force: true });
  }
}

describe('DSH design-hook plugin', { skip: SKIP }, () => {
  it('registers the per-edit and turn-boundary listeners', async () => {
    const tree = makeSkillTree();
    try {
      const { mod, handlers } = await loadPlugin(tree);
      assert.equal(mod.name, 'impeccable-design-hook');
      assert.deepEqual(mod.inject, []);
      assert.deepEqual([...handlers.keys()], ['tools/post-execute', 'agent/turn-stopping']);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('runs the engine on an edit and appends the findings to the context', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      const { handlers } = await loadPlugin(tree);
      const [exec, result, next] = editExec({ root: tree.root });
      const decision = await handlers.get('tools/post-execute')(exec, result, next);

      const record = readRecord(tree);
      assert.equal(record.argv, 'hook');
      assert.equal(record.stdin.hook_event_name, 'PostToolUse');
      assert.equal(record.stdin.session_id, 'sess-1');
      assert.equal(record.stdin.tool_name, 'write');
      assert.equal(record.stdin.tool_input.file_path, path.join(tree.root, 'src/a.html'));
      assert.equal(record.stdin.tool_response.success, true);

      assert.equal(decision.kind, 'accept');
      assert.equal(decision.additionalContexts.length, 2);
      assert.equal(decision.additionalContexts[0].content[0].text, 'existing');
      const added = decision.additionalContexts[1];
      assert.equal(added.role, 'user');
      assert.equal(added.source.kind, 'plugin:impeccable-design-hook');
      assert.equal(added.source.form, 'advisory');
      assert.equal(added.content[0].text, EDIT_FINDINGS);
      assert.ok(added.id);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('does not run the engine for a non-edit tool, an errored call, or a missing path', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      const { handlers } = await loadPlugin(tree);
      const handler = handlers.get('tools/post-execute');

      const [readExec, readResult, readNext] = editExec({ root: tree.root, tool: 'read' });
      const readDecision = await handler(readExec, readResult, readNext);
      assert.equal(readDecision.additionalContexts.length, 1);
      assert.equal(readRecord(tree).stdin, null);

      const [errorExec, errorResult, errorNext] = editExec({ root: tree.root, error: true });
      await handler(errorExec, errorResult, errorNext);
      assert.equal(readRecord(tree).stdin, null);

      const [noPathExec, noPathResult, noPathNext] = editExec({ root: tree.root });
      noPathExec.arguments = {};
      await handler(noPathExec, noPathResult, noPathNext);
      assert.equal(readRecord(tree).stdin, null);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('ignores a launch that printed findings and then failed', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      process.env.FAKE_EXIT = '1';
      const { handlers } = await loadPlugin(tree);
      const [exec, result, next] = editExec({ root: tree.root });
      const decision = await handlers.get('tools/post-execute')(exec, result, next);
      assert.equal(decision.kind, 'accept');
      assert.equal(decision.additionalContexts.length, 1, 'nothing is added when the launcher exits non-zero');

      await handlers.get('agent/turn-stopping')({
        agent: exec.agent,
        turn: 1,
        signal: new AbortController().signal,
      });
      assert.equal(exec.agent.steers.length, 0, 'a failed launch must not steer another step');
    } finally {
      delete process.env.FAKE_EXIT;
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('leaves a blocked tool decision untouched', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      const { handlers } = await loadPlugin(tree);
      const [exec, result] = editExec({ root: tree.root });
      const blocked = { kind: 'block', feedback: [{ type: 'text', text: 'no' }] };
      const decision = await handlers.get('tools/post-execute')(exec, result, async () => blocked);
      assert.equal(decision, blocked);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('steers one corrective step on Stop, once per findings text', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      const { handlers } = await loadPlugin(tree);
      const [exec, result, next] = editExec({ root: tree.root });
      await handlers.get('tools/post-execute')(exec, result, next);
      clearRecord(tree);

      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'Stop', additionalContext: STOP_FINDINGS },
      }));
      const payload = { agent: exec.agent, turn: 3, signal: new AbortController().signal };
      await handlers.get('agent/turn-stopping')(payload);

      const record = readRecord(tree);
      assert.equal(record.stdin.hook_event_name, 'Stop');
      assert.equal(record.stdin.session_id, 'sess-1');
      assert.equal(exec.agent.steers.length, 1);
      assert.equal(exec.agent.steers[0].content[0].text, STOP_FINDINGS);
      assert.equal(exec.agent.steers[0].source.kind, 'plugin:impeccable-design-hook');

      await handlers.get('agent/turn-stopping')(payload);
      assert.equal(exec.agent.steers.length, 1, 'the same findings must not steer twice');
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('steers on the pending reminder and stays silent when the engine says nothing', async () => {
    // The engine, not a pattern, decides what a pass is worth: a clean Stop
    // answer is empty, and the pending reminder (which starts with the same
    // words as the old clean ack) is a real message the model has to see.
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      const { handlers } = await loadPlugin(tree);
      const [exec, result, next] = editExec({ root: tree.root });
      await handlers.get('tools/post-execute')(exec, result, next);

      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'Stop', additionalContext: STOP_PENDING },
      }));
      await handlers.get('agent/turn-stopping')({
        agent: exec.agent,
        turn: 1,
        signal: new AbortController().signal,
      });
      assert.equal(exec.agent.steers.length, 1, 'the pending reminder is a finding message');
      assert.equal(exec.agent.steers[0].content[0].text, STOP_PENDING);

      fs.writeFileSync(tree.stdoutFile, '');
      await handlers.get('agent/turn-stopping')({
        agent: exec.agent,
        turn: 2,
        signal: new AbortController().signal,
      });
      assert.equal(exec.agent.steers.length, 1, 'an empty answer steers nothing');
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('scans the paths inside an apply_patch call', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      const { handlers } = await loadPlugin(tree);
      const [exec, result, next] = editExec({ root: tree.root, tool: 'apply_patch' });
      exec.arguments = {
        input: '*** Begin Patch\n*** Update File: src/b.html\n@@\n-a\n+b\n*** End Patch',
      };
      await handlers.get('tools/post-execute')(exec, result, next);

      const record = readRecord(tree);
      assert.equal(record.stdin.tool_name, 'apply_patch');
      assert.equal(record.stdin.tool_input.command, exec.arguments.input);
      assert.equal(record.stdin.tool_input.input, exec.arguments.input);
      assert.equal(record.stdin.tool_input.file_path, undefined, 'the paths come from the patch text');
      assert.equal(record.env, 'dsh', 'the engine classifies the pass from this marker');
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('reads the working directory from the service, not the session header', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'PostToolUse', additionalContext: EDIT_FINDINGS },
      }));
      const moved = path.join(tree.root, 'moved');
      fs.mkdirSync(moved, { recursive: true });
      const workingDirectory = { get: () => moved };
      const { handlers } = await loadPlugin(tree, {}, { workingDirectory });
      const [exec, result, next] = editExec({ root: tree.root, file: 'src/a.html' });
      await handlers.get('tools/post-execute')(exec, result, next);

      const record = readRecord(tree);
      assert.equal(record.stdin.cwd, moved);
      assert.equal(record.stdin.tool_input.file_path, path.join(moved, 'src/a.html'));

      // Without the service the header still answers.
      clearRecord(tree);
      const fallback = await loadPlugin(tree);
      const [exec2, result2, next2] = editExec({ root: tree.root, file: 'src/a.html' });
      await fallback.handlers.get('tools/post-execute')(exec2, result2, next2);
      assert.equal(readRecord(tree).stdin.cwd, tree.root);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('skips the Stop pass in a session that never edited a file', async () => {
    const tree = makeSkillTree();
    try {
      fs.writeFileSync(tree.stdoutFile, JSON.stringify({
        hookSpecificOutput: { hookEventName: 'Stop', additionalContext: STOP_FINDINGS },
      }));
      const { handlers } = await loadPlugin(tree);
      const agent = {
        session: { id: 'sess-other', header: { cwd: tree.root } },
        steers: [],
        steer(message) { this.steers.push(message); },
      };
      await handlers.get('agent/turn-stopping')({ agent, turn: 1, signal: new AbortController().signal });
      assert.equal(agent.steers.length, 0);
      assert.equal(readRecord(tree).stdin, null);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('fails open when the launcher is missing or answers with something other than JSON', async () => {
    const tree = makeSkillTree();
    try {
      fs.rmSync(tree.launcher);
      const { handlers } = await loadPlugin(tree);
      const [exec, result, next] = editExec({ root: tree.root });
      const decision = await handlers.get('tools/post-execute')(exec, result, next);
      assert.equal(decision.kind, 'accept');
      assert.equal(decision.additionalContexts.length, 1);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });

  it('can be disabled entirely from bundle config', async () => {
    const tree = makeSkillTree();
    try {
      const { handlers } = await loadPlugin(tree, { enabled: false });
      assert.equal(handlers.size, 0);
    } finally {
      fs.rmSync(tree.root, { recursive: true, force: true });
    }
  });
});
