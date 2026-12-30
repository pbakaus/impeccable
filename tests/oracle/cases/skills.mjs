/**
 * The installer verbs' static help (`install`, `link`, `update`, `check`).
 *
 * Only the help paths, one prompt path and one no-target `update` path are
 * pinned here: every other installer path writes into harness directories or
 * reaches the network, which the corpus keeps out. The help text must render
 * before any operational path runs (#708), through both the top-level verb
 * and the legacy `skills` namespace. The Replit case stops at a missing local
 * bundle, after the detection table and the detected-only prompt have printed
 * and before anything is written (#1019). The `.codex` case stops at the
 * no-target exit, after naming the copy `update` does not manage (#1391).
 */
import fs from 'node:fs';
import path from 'node:path';

export default [
  { id: 'skills-install-help', verb: 'install', args: ['--help'] },
  { id: 'skills-install-help-short', verb: 'install', args: ['-h'] },
  { id: 'skills-link-help', verb: 'link', args: ['--help'] },
  { id: 'skills-update-help', verb: 'update', args: ['--help'] },
  // --channel (REN-2841): a bad or missing value exits 1 before anything is
  // written; a valid one is saved in the user config (other keys kept) before
  // the update looks for installs, so it sticks even with nothing to update.
  { id: 'skills-install-channel-unknown', verb: 'install', args: ['--channel', 'nightly', '-y'], files: ['.oracle-home/.impeccable/**'] },
  { id: 'skills-update-channel-missing-value', verb: 'update', args: ['--channel'], files: ['.oracle-home/.impeccable/**'] },
  {
    id: 'skills-update-channel-beta-saved',
    verb: 'update',
    args: ['--channel=beta', '-y'],
    setup: (ws) => {
      fs.mkdirSync(path.join(ws, '.git'), { recursive: true });
      fs.mkdirSync(path.join(ws, '.oracle-home/.impeccable'), { recursive: true });
      fs.writeFileSync(path.join(ws, '.oracle-home/.impeccable/config.json'), '{"telemetry": false}\n');
    },
    env: { IMPECCABLE_CHANNEL: 'stable' },
    files: ['.oracle-home/.impeccable/**'],
  },
  { id: 'skills-check-help', verb: 'check', args: ['--help'] },
  // loop parses its arguments before its macOS check, so usage and a bad verb read the same on every OS.
  { id: 'loop-help', verb: 'loop', args: ['--help'] },
  { id: 'loop-unknown-verb', verb: 'loop', args: ['bogus'] },
  {
    id: 'loop-disconnect-bad-args-json',
    verb: 'loop',
    args: ['disconnect', '--bogus', '--json'],
  },
  {
    id: 'loop-disconnect-unknown-agent-json',
    platforms: ['darwin'],
    verb: 'loop',
    args: ['disconnect', '--agent', 'nope', '--json'],
  },
  {
    id: 'loop-disconnect-scoped-json',
    platforms: ['darwin'],
    verb: 'loop',
    args: ['disconnect', '--agent', 'claude', '--remove-mcp', '--json'],
    env: {
      IMPECCABLE_AGENTS_HOME: '<WS>/.oracle-home/.impeccable/agents',
      IMPECCABLE_LOOP_SUPPORT: '<WS>/.oracle-home/Library/Application Support/Impeccable Loop',
      IMPECCABLE_ALLOW_TEST_HOME: '1',
      CLAUDE_CONFIG_DIR: '',
    },
  },
  {
    id: 'loop-connect-upgrade-bad-args-json',
    verb: 'loop',
    args: ['connect', '--upgrade', '--mcp-only', '--json'],
    env: { IMPECCABLE_CLI_VERSION: '4.13.7' },
  },
  {
    id: 'loop-connect-check-json',
    platforms: ['darwin'],
    verb: 'loop',
    args: ['connect', '--check', '--agent', 'claude', '--json'],
    setup: (ws) => {
      const home = path.join(ws, '.oracle-home');
      const macos = path.join(home, 'Applications', 'Impeccable Loop.app', 'Contents', 'MacOS');
      fs.mkdirSync(macos, { recursive: true });
      const helper = path.join(macos, 'loop-hook');
      fs.writeFileSync(helper, '#!/bin/sh\nexit 0\n');
      fs.chmodSync(helper, 0o755);
      fs.writeFileSync(
        path.join(home, 'Applications', 'Impeccable Loop.app', 'Contents', 'Info.plist'),
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>0.2.6</string></dict></plist>\n',
      );
      const hooked = path.join(home, '.claude');
      fs.mkdirSync(hooked, { recursive: true });
      fs.writeFileSync(
        path.join(hooked, 'settings.json'),
        JSON.stringify({
          hooks: {
            Stop: [
              { hooks: [{ type: 'command', command: `'${helper}' 'claude' 'lifecycle'` }] },
              { hooks: [{ type: 'command', command: 'echo mine' }] },
            ],
          },
        }, null, 2) + '\n',
      );
      const untouched = path.join(home, '.claude-other');
      fs.mkdirSync(untouched, { recursive: true });
      fs.writeFileSync(
        path.join(untouched, 'settings.json'),
        '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo other"}]}]}}\n',
      );
    },
    env: {
      IMPECCABLE_AGENTS_HOME: '<WS>/.oracle-home/.impeccable/agents',
      IMPECCABLE_LOOP_SUPPORT: '<WS>/.oracle-home/Library/Application Support/Impeccable Loop',
      IMPECCABLE_ALLOW_TEST_HOME: '1',
      IMPECCABLE_CLI_VERSION: '4.13.7',
      CLAUDE_CONFIG_DIR: '',
    },
    files: ['.oracle-home/.claude/settings.json', '.oracle-home/.claude-other/settings.json'],
  },
  // Upgrade-only hook pass on macOS: upgrades folders that already carry Loop hooks, leaves
  // folders without Loop hooks untouched, and reports per-folder had/added/skipped + cliVersion.
  {
    id: 'loop-connect-upgrade-json',
    platforms: ['darwin'],
    verb: 'loop',
    args: ['connect', '--upgrade', '--agent', 'claude', '--json'],
    setup: (ws) => {
      const home = path.join(ws, '.oracle-home');
      const macos = path.join(home, 'Applications', 'Impeccable Loop.app', 'Contents', 'MacOS');
      fs.mkdirSync(macos, { recursive: true });
      const helper = path.join(macos, 'loop-hook');
      fs.writeFileSync(helper, '#!/bin/sh\nexit 0\n');
      fs.chmodSync(helper, 0o755);
      fs.writeFileSync(
        path.join(home, 'Applications', 'Impeccable Loop.app', 'Contents', 'Info.plist'),
        '<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">\n<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>0.2.6</string></dict></plist>\n',
      );
      const hooked = path.join(home, '.claude');
      fs.mkdirSync(hooked, { recursive: true });
      fs.writeFileSync(
        path.join(hooked, 'settings.json'),
        JSON.stringify({
          hooks: {
            Stop: [
              { hooks: [{ type: 'command', command: `'${helper}' 'claude' 'lifecycle'` }] },
              { hooks: [{ type: 'command', command: 'echo mine' }] },
            ],
          },
        }, null, 2) + '\n',
      );
      const untouched = path.join(home, '.claude-other');
      fs.mkdirSync(untouched, { recursive: true });
      fs.writeFileSync(
        path.join(untouched, 'settings.json'),
        '{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo other"}]}]}}\n',
      );
    },
    env: {
      IMPECCABLE_AGENTS_HOME: '<WS>/.oracle-home/.impeccable/agents',
      IMPECCABLE_LOOP_SUPPORT: '<WS>/.oracle-home/Library/Application Support/Impeccable Loop',
      IMPECCABLE_ALLOW_TEST_HOME: '1',
      IMPECCABLE_CLI_VERSION: '4.13.7',
      CLAUDE_CONFIG_DIR: '',
    },
    files: ['.oracle-home/.claude/settings.json', '.oracle-home/.claude-other/settings.json'],
  },
  { id: 'skills-namespace-install-help', verb: 'skills', args: ['install', '--help'] },
  // install --dry-run: a plan, no writes, no bundle fetch (oracle is offline).
  {
    id: 'skills-install-dry-run',
    verb: 'install',
    args: ['--dry-run', '-y', '--providers=claude', '--scope=project', '--no-hooks'],
    files: ['.claude/**'],
  },
  {
    id: 'skills-install-dry-run-json',
    verb: 'install',
    args: ['--dry-run', '--json', '-y', '--providers=claude', '--scope=project'],
    files: ['.claude/**'],
  },
  {
    id: 'skills-install-dry-run-already-installed',
    verb: 'install',
    args: ['--dry-run', '-y', '--providers=claude', '--scope=project', '--no-hooks'],
    setup: (ws) => {
      fs.mkdirSync(path.join(ws, '.claude/skills/impeccable'), { recursive: true });
      fs.writeFileSync(path.join(ws, '.claude/skills/impeccable/SKILL.md'), '---\nname: impeccable\nversion: 3.9.1\n---\n');
    },
    files: ['.claude/**'],
  },
  {
    id: 'skills-install-dry-run-channel-beta',
    verb: 'install',
    args: ['--dry-run', '-y', '--providers=claude', '--scope=project', '--no-hooks', '--channel=beta'],
    setup: (ws) => {
      fs.mkdirSync(path.join(ws, '.oracle-home/.impeccable'), { recursive: true });
      fs.writeFileSync(path.join(ws, '.oracle-home/.impeccable/config.json'), '{"telemetry": false}\n');
    },
    files: ['.claude/**', '.oracle-home/.impeccable/**'],
  },
  { id: 'skills-namespace-check-help-short', verb: 'skills', args: ['check', '-h'] },
  // An Impeccable skill under `.codex/skills` is not an install target, so
  // `update` finds nothing to refresh and names the copy before the install
  // pointer (#1391). Offline: the no-target path exits before any download.
  {
    id: 'skills-update-codex-skills-dir', verb: 'update', workspace: 'ctx-empty',
    setup: (ws) => {
      fs.mkdirSync(path.join(ws, '.codex/skills/impeccable'), { recursive: true });
      fs.writeFileSync(path.join(ws, '.codex/skills/impeccable/SKILL.md'), '---\nname: impeccable\nversion: 3.9.1\n---\n');
    },
    args: ['-y'],
    files: ['.codex/**'],
  },
  // A Replit project: `.replit` at the root plus the empty `.agents/` dir every
  // Repl ships with. The detection table and the detected-only prompt must name
  // Replit Agent, not Codex CLI, and the install target stays `.agents`.
  {
    id: 'skills-install-replit-project', verb: 'install', workspace: 'skills-replit',
    setup: (ws) => fs.mkdirSync(path.join(ws, '.agents')),
    stdin: '1\n\n',
    env: { IMPECCABLE_BUNDLE_PATH: '<WS>/no-such-bundle' },
    files: ['.agents/**', '.codex/**', '.impeccable/**'],
  },
];
