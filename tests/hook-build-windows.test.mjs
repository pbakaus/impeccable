import { it } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { buildClaudePluginHooksManifest } from '../scripts/lib/transformers/hooks.js';

it('runs the shared plugin commandWindows from Windows shells with a spaced plugin path', { skip: process.platform !== 'win32' }, () => {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-hook-'));
  const pluginRoot = path.join(temp, 'plugin with spaces æø');
  const scripts = path.join(pluginRoot, 'skills', 'impeccable', 'scripts');
  const launcher = path.join(scripts, 'impeccable.cmd');
  fs.mkdirSync(scripts, { recursive: true });
  const template = buildClaudePluginHooksManifest().hooks.PostToolUse[0].hooks[0].commandWindows;
  const command = template.replaceAll('${CLAUDE_PLUGIN_ROOT}', pluginRoot);
  const shells = [
    ['powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', command]],
    ['cmd.exe', ['/d', '/s', '/c', command]],
  ];
  if (spawnSync('pwsh.exe', ['-NoProfile', '-Command', 'exit 0']).status === 0) {
    shells.push(['pwsh.exe', ['-NoProfile', '-NonInteractive', '-Command', command]]);
  }
  try {
    fs.writeFileSync(launcher, '@echo off\r\necho hook-ran-%1\r\nexit /b 0\r\n');
    for (const [shell, args] of shells) {
      const result = spawnSync(shell, args, { encoding: 'utf8', windowsVerbatimArguments: shell === 'cmd.exe' });
      assert.equal(result.status, 0, `${shell}: ${result.stderr}`);
      assert.match(result.stdout, /hook-ran-hook/, shell);
    }
    fs.writeFileSync(launcher, '@echo off\r\nexit /b 7\r\n');
    for (const [shell, args] of shells) {
      const result = spawnSync(shell, args, { encoding: 'utf8', windowsVerbatimArguments: shell === 'cmd.exe' });
      assert.ok(result.status > 0, `${shell}: launcher failure must remain nonzero`);
    }
    fs.rmSync(launcher);
    for (const [shell, args] of shells) {
      const result = spawnSync(shell, args, { encoding: 'utf8', windowsVerbatimArguments: shell === 'cmd.exe' });
      assert.equal(result.status, 0, `${shell}: missing launcher should be skipped`);
    }
  } finally {
    fs.rmSync(temp, { recursive: true, force: true });
  }
});

// Runs the built `command` (PostToolUse) the way Claude Code does: Git Bash or sh get it
// as a script, PowerShell gets the `${CLAUDE_PLUGIN_ROOT}` token rewritten plus its tail.
const PS_TAIL = '\n; if (-not $?) { if ($LASTEXITCODE -eq 2) { exit 2 } }';
const GIT_BASH = 'C:\\Program Files\\Git\\bin\\bash.exe';
const POWERSHELLS = ['powershell.exe', 'pwsh.exe'];

function runCommand(shell, root) {
  const command = buildClaudePluginHooksManifest().hooks.PostToolUse[0].hooks[0].command;
  const options = { encoding: 'utf8', input: '{"probe":1}\n', timeout: 120_000 };
  if (POWERSHELLS.includes(shell)) {
    const line = command.replaceAll('${CLAUDE_PLUGIN_ROOT}', '${env:CLAUDE_PLUGIN_ROOT}') + PS_TAIL;
    return spawnSync(shell, ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', line],
      { ...options, env: { ...process.env, CLAUDE_PLUGIN_ROOT: root } });
  }
  const bashRoot = shell === GIT_BASH ? root.replaceAll('\\', '/') : root;
  return spawnSync(command, [], { ...options, shell, env: { ...process.env, CLAUDE_PLUGIN_ROOT: bashRoot } });
}

const shells = process.platform === 'win32' ? [...POWERSHELLS, GIT_BASH] : ['/bin/sh'];
for (const shell of shells) {
  const optional = shell === 'pwsh.exe' || shell === GIT_BASH;
  const present = !optional || (shell === GIT_BASH
    ? fs.existsSync(shell)
    : spawnSync(shell, ['-NoProfile', '-Command', 'exit 0']).status === 0);
  const skip = !present && !process.env.CI ? `${shell} not installed` : false;
  it(`runs the Claude plugin command under ${shell} with a hostile plugin path (#1359)`, { skip }, () => {
    const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-hook-'));
    const root = path.join(temp, "plugin with spaces and 'quote æø");
    const scripts = path.join(root, 'skills', 'impeccable', 'scripts');
    const sh = path.join(scripts, 'impeccable');
    const cmd = path.join(scripts, 'impeccable.cmd');
    const isPowerShell = POWERSHELLS.includes(shell);
    const marker = isPowerShell ? 'cmd-hook' : 'sh-hook';
    fs.mkdirSync(scripts, { recursive: true });
    try {
      fs.writeFileSync(path.join(scripts, 'out.json'), '{"note":"æ → ø"}\n', 'utf8');
      fs.writeFileSync(sh, '#!/bin/sh\necho "sh-$1"\ncat\ncat "$(dirname "$0")/out.json"\nexit 2\n');
      fs.writeFileSync(cmd, '@echo off\r\necho cmd-%1\r\nfindstr "^"\r\ntype "%~dp0out.json"\r\nexit /b 2\r\n');
      let result = runCommand(shell, root);
      assert.equal(result.status, 2, `${shell}: ${result.stderr}`);
      assert.equal(result.stdout.replaceAll('\r\n', '\n'), `${marker}\n{"probe":1}\n{"note":"æ → ø"}\n`,
        `${shell}: ${result.stderr}`);
      fs.rmSync(sh);
      fs.rmSync(cmd);
      result = runCommand(shell, root);
      assert.equal(result.status, 0, `${shell}: ${result.stderr}`);
      assert.equal(result.stdout, '', `${shell}: ${result.stderr}`);
    } finally {
      fs.rmSync(temp, { recursive: true, force: true });
    }
  });
}
