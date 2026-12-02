/**
 * Integration tests for the design-hook build pipeline.
 * Run: node --test tests/hook-build.test.mjs
 */

import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import {
  buildClaudeSettingsManifest,
  buildClaudePluginHooksManifest,
  buildCodexHooksManifest,
  buildCodexPluginHooksManifest,
  buildCursorHooksManifest,
  buildGitHubHooksManifest,
  buildGeminiHooksManifest,
  buildAntigravityHooksManifest,
  hooksJsonFor,
} from '../scripts/lib/transformers/hooks.js';
import { createTransformer, PROVIDERS } from '../scripts/lib/transformers/index.js';
import { readSourceFiles } from '../scripts/lib/utils.js';

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function readJson(rel) {
  return JSON.parse(fs.readFileSync(path.join(REPO_ROOT, rel), 'utf8'));
}

// Every hook command is the launcher shipped in the skill's scripts dir,
// invoked as `<scripts>/impeccable <verb>` behind an existence guard: a
// missing launcher exits 0 (issue #399: user-level manifests fire in every
// project) and a present one keeps its own exit code, so Claude's exit-2
// blocking signal still reaches the agent. No runtime probe: the launcher
// runs a self-contained binary, so there is no Node on the path to check.
function expectCommand(command, expectedScriptsDir, verb = 'hook') {
  assert.equal(typeof command, 'string');
  const launcher = `${expectedScriptsDir}/impeccable`;
  assert.ok(command.includes(launcher), `missing ${launcher} in ${command}`);
  assert.match(
    command,
    new RegExp(`^\\[ ! -f "[^"]*/impeccable" \\] \\|\\| "[^"]*/impeccable" ${verb}$`),
    `missing existence guard around the launcher in ${command}`,
  );
  assert.ok(!command.includes('node '), `hook command must not depend on node: ${command}`);
  assert.ok(!command.includes('.mjs'), `hook command still names a Node script: ${command}`);
}

function expectWindowsCommand(command, expectedScriptsDir, verb = 'hook') {
  assert.equal(typeof command, 'string');
  const launcher = `"${expectedScriptsDir.replaceAll('/', '\\')}\\impeccable.cmd"`;
  assert.equal(command, `cmd /c if exist ${launcher} ${launcher} ${verb}`);
}

function manifestCommands(manifest) {
  const commands = [];
  const walk = (value) => {
    if (Array.isArray(value)) { value.forEach(walk); return; }
    if (value && typeof value === 'object') {
      if (typeof value.command === 'string') commands.push(value.command);
      if (typeof value.bash === 'string') commands.push(value.bash);
      Object.values(value).forEach(walk);
    }
  };
  walk(manifest.hooks);
  return commands;
}

describe('hook manifest builders', () => {
  it('builds Gemini native session and completion hooks with millisecond timeouts', () => {
    const manifest = buildGeminiHooksManifest();
    assert.deepEqual(Object.keys(manifest.hooks), ['BeforeTool', 'AfterAgent']);
    assert.equal(manifest.hooks.BeforeTool[0].matcher, '^run_shell_command$');
    assert.equal(manifest.hooks.BeforeTool[0].hooks[0].timeout, 5000);
    assert.equal(manifest.hooks.AfterAgent[0].hooks[0].timeout, 30000);
    // Gemini substitutes $GEMINI_PROJECT_DIR with a shell-escaped path before
    // bash runs the command, so the token is bare, not double-quoted.
    const launcher = '$GEMINI_PROJECT_DIR/.gemini/skills/impeccable/scripts/impeccable';
    for (const event of ['BeforeTool', 'AfterAgent']) {
      assert.equal(manifest.hooks[event][0].hooks[0].command, `[ ! -f ${launcher} ] || ${launcher} hook`);
    }
  });
  it('builds Claude project settings for the real detector hook', () => {
    const manifest = buildClaudeSettingsManifest();
    const group = manifest.hooks.PostToolUse[0];
    const handler = group.hooks[0];

    assert.equal(group.matcher, 'Edit|Write');
    assert.doesNotMatch(manifest.description, /MultiEdit/);
    assert.equal(handler.type, 'command');
    assert.equal(handler.timeout, 5);
    assert.equal(handler.statusMessage, 'Checking UI changes');
    expectCommand(handler.command, '.claude/skills/impeccable/scripts');
    assert.ok(handler.command.includes('${CLAUDE_PROJECT_DIR}'));
    assert.equal(handler.args, undefined);
    expectCommand(manifest.hooks.SessionStart[0].hooks[0].command, '.claude/skills/impeccable/scripts');
    assert.equal(manifest.hooks.SessionStart[0].hooks[0].timeout, 5);

    // Stop deep pass: same script, no matcher, longer budget.
    const stop = manifest.hooks.Stop[0].hooks[0];
    assert.equal(manifest.hooks.Stop[0].matcher, undefined);
    assert.equal(stop.timeout, 30);
    assert.equal(stop.statusMessage, 'Design deep pass');
    expectCommand(stop.command, '.claude/skills/impeccable/scripts');
  });

  // `impeccable hooks on` (crates/context/src/hook_wiring.rs) asserts the same
  // fixtures, so the installer and the repair write one manifest (#1307).
  it('matches the shared manifest fixtures the engine also pins', () => {
    for (const [manifest, file] of [
      [buildClaudeSettingsManifest(), 'claude-settings.json'],
      [buildCodexHooksManifest('.agents'), 'codex-hooks.json'],
      [buildCursorHooksManifest(), 'cursor-hooks.json'],
      [buildGitHubHooksManifest(), 'github-hooks.json'],
      [buildGeminiHooksManifest(), 'gemini-settings.json'],
    ]) {
      assert.deepEqual(manifest, readJson(`tests/fixtures/hook-manifests/${file}`), file);
    }
  });

  it('builds Codex project-local hooks for the real detector hook', () => {
    // Default install dir is `.codex`: a `.codex`-directory install keeps the
    // skill payload at `.codex/skills/...`, so the hook must point there (not at
    // a hardcoded `.agents`, which no-ops on such installs).
    const manifest = buildCodexHooksManifest();
    assert.equal(manifest.description, undefined);
    const group = manifest.hooks.PostToolUse[0];
    const handler = group.hooks[0];

    assert.equal(group.matcher, 'Edit|Write|apply_patch');
    assert.equal(handler.type, 'command');
    assert.equal(handler.timeout, 5);
    assert.equal(handler.statusMessage, 'Checking UI changes');
    expectCommand(handler.command, '.codex/skills/impeccable/scripts');
    assert.ok(!handler.command.includes('git rev-parse --show-toplevel'));
    assert.ok(!handler.command.includes('${PLUGIN_ROOT}'));
    assert.equal(manifest.hooks.SessionStart, undefined);

    // Codex dispatches a native Stop event (turn scope), so it gets the deep
    // pass too.
    const stop = manifest.hooks.Stop[0].hooks[0];
    assert.equal(stop.timeout, 30);
    expectCommand(stop.command, '.codex/skills/impeccable/scripts');

    // Codex 0.146.0+ selects `commandWindows` on Windows (issue #452), where
    // the POSIX guard is not a command; that form calls impeccable.cmd.
    expectWindowsCommand(handler.commandWindows, '.codex/skills/impeccable/scripts');
    expectWindowsCommand(stop.commandWindows, '.codex/skills/impeccable/scripts');
  });

  it('derives the Codex hook payload path from the install dir', () => {
    // Each install dir gets a manifest pointing at its own skills payload: a
    // `.codex`-directory install at `.codex/skills`, a `.agents` (Codex repo
    // skills) install at `.agents/skills`.
    const codexDir = buildCodexHooksManifest('.codex');
    expectCommand(codexDir.hooks.PostToolUse[0].hooks[0].command, '.codex/skills/impeccable/scripts');
    expectCommand(codexDir.hooks.Stop[0].hooks[0].command, '.codex/skills/impeccable/scripts');

    const agentsDir = buildCodexHooksManifest('.agents');
    expectCommand(agentsDir.hooks.PostToolUse[0].hooks[0].command, '.agents/skills/impeccable/scripts');
    expectCommand(agentsDir.hooks.Stop[0].hooks[0].command, '.agents/skills/impeccable/scripts');
    assert.ok(!agentsDir.hooks.PostToolUse[0].hooks[0].command.includes('.codex/skills'));

    // hooksJsonFor threads the provider's configDir through to the builder.
    expectCommand(
      hooksJsonFor('codex', { configDir: '.agents' }).hooks.PostToolUse[0].hooks[0].command,
      '.agents/skills/impeccable/scripts',
    );
    expectCommand(
      hooksJsonFor('codex').hooks.PostToolUse[0].hooks[0].command,
      '.codex/skills/impeccable/scripts',
    );
  });

  it('builds one Cursor post-edit hook on postToolUse', () => {
    const manifest = buildCursorHooksManifest();
    const afterEdit = manifest.hooks.postToolUse[0];

    assert.equal(manifest.version, 1);
    assert.deepEqual(Object.keys(manifest.hooks), ['postToolUse']);
    // The before-edit gate is retired; afterFileEdit's response never reaches
    // the agent, and Cursor's stop can only send a follow-up user turn (#1061).
    assert.equal(manifest.hooks.preToolUse, undefined);
    assert.equal(manifest.hooks.afterFileEdit, undefined);
    assert.equal(manifest.hooks.stop, undefined);
    assert.equal(manifest.hooks.sessionStart, undefined);
    assert.equal(afterEdit.matcher, '^Write$');
    expectCommand(afterEdit.command, '.cursor/skills/impeccable/scripts');
    assert.equal(afterEdit.timeout, 5);
  });

  it('builds GitHub Copilot repo-level hooks for the real detector hook', () => {
    const manifest = buildGitHubHooksManifest();
    const entry = manifest.hooks.postToolUse[0];

    // GitHub's schema: flat entries (no nested `hooks`), lowercase event key,
    // `bash`/`timeoutSec`, and a full-match `matcher` against the tool name.
    assert.equal(manifest.version, 1);
    assert.equal(Object.keys(manifest.hooks).length, 1);
    assert.equal(entry.type, 'command');
    assert.equal(entry.matcher, 'edit|create|apply_patch');
    assert.equal(entry.timeoutSec, 5);
    assert.equal(entry.timeout, undefined);
    assert.equal(entry.command, undefined);
    expectCommand(entry.bash, '.github/skills/impeccable/scripts');
    assert.ok(entry.bash.includes('git rev-parse --show-toplevel'));
    assert.equal(manifest.hooks.PostToolUse, undefined);
    assert.equal(manifest.hooks.preToolUse, undefined);
  });

  it('gives the Claude plugin manifest what VS Code needs on every handler (#1249)', () => {
    const manifest = buildClaudePluginHooksManifest();
    // Through `sh`: VS Code's agent host syncs the launcher without its executable bit.
    const launcher = '${CLAUDE_PLUGIN_ROOT}/skills/impeccable/scripts/impeccable';
    // VS Code takes `windows` over `command` on Windows. Unquoted for a runner that spawns `cmd.exe /c` and escapes double quotes.
    const windowsForm = 'cmd /c if exist ${CLAUDE_PLUGIN_ROOT}\\skills\\impeccable\\scripts\\impeccable.cmd '
      + '${CLAUDE_PLUGIN_ROOT}\\skills\\impeccable\\scripts\\impeccable.cmd hook';
    for (const event of ['SessionStart', 'PostToolUse', 'Stop']) {
      const handler = manifest.hooks[event][0].hooks[0];
      const shim = '$env:CLAUDE_PLUGIN_ROOT\\skills\\impeccable\\scripts\\impeccable.cmd';
      const command = `echo \\' >/dev/null; [ ! -f "${launcher}" ] || sh "${launcher}" hook # \\' | Out-Null; `
        + `if (Test-Path -LiteralPath "${shim}") { & "${shim}" hook }`;
      assert.equal(handler.command, command, `${event} command`);
      assert.equal(handler.windows, windowsForm, `${event} windows`);
      const codexWindows = 'cmd /c if exist "${CLAUDE_PLUGIN_ROOT}\\skills\\impeccable\\scripts\\impeccable.cmd" '
        + '"${CLAUDE_PLUGIN_ROOT}\\skills\\impeccable\\scripts\\impeccable.cmd" hook';
      assert.equal(handler.commandWindows, codexWindows, `${event} commandWindows`);
      assert.deepEqual(handler.env, { IMPECCABLE_HOOK_HARNESS: 'vscode' }, `${event} env`);
    }
  });

  it('emits commandWindows for Codex and the shared Claude plugin manifest', () => {
    // Codex reads `commandWindows` from both its own manifests and the shared
    // Claude plugin manifest. Other provider-specific manifests stay unchanged.
    const withWindows = [buildCodexHooksManifest(), buildCodexPluginHooksManifest(), buildClaudePluginHooksManifest()];
    const without = [
      buildClaudeSettingsManifest(),
      buildCursorHooksManifest(),
      buildGitHubHooksManifest(),
    ];
    const entries = (manifest) => {
      const out = [];
      const walk = (value) => {
        if (Array.isArray(value)) { value.forEach(walk); return; }
        if (value && typeof value === 'object') {
          if (typeof value.command === 'string' || typeof value.bash === 'string') out.push(value);
          Object.values(value).forEach(walk);
        }
      };
      walk(manifest.hooks);
      return out;
    };
    for (const manifest of withWindows) {
      for (const entry of entries(manifest)) {
        assert.equal(typeof entry.commandWindows, 'string', `missing commandWindows in ${JSON.stringify(entry)}`);
        assert.ok(entry.commandWindows.includes('impeccable.cmd'));
      }
    }
    for (const manifest of without) {
      for (const entry of entries(manifest)) {
        assert.equal(entry.commandWindows, undefined, `unexpected commandWindows in ${JSON.stringify(entry)}`);
      }
    }
    for (const manifest of [...withWindows, ...without]) {
      for (const command of manifestCommands(manifest)) {
        assert.ok(!/node|systemMessage|node-unsupported/.test(command), `Node-era fragment in ${command}`);
      }
    }
  });

  it('routes supported hook builders and leaves other providers alone', () => {
    assert.ok(hooksJsonFor('claude'));
    assert.ok(hooksJsonFor('codex'));
    assert.ok(hooksJsonFor('cursor'));
    assert.ok(hooksJsonFor('github'));
    assert.equal(hooksJsonFor('grok'), null);
    assert.ok(hooksJsonFor('gemini'));
    assert.ok(hooksJsonFor('antigravity'));
    assert.equal(hooksJsonFor('omp'), null);
    assert.equal(hooksJsonFor('devin'), null);
    assert.equal(hooksJsonFor('hermes'), null);
    assert.equal(hooksJsonFor('pi'), null);
    assert.equal(hooksJsonFor('unrecognized'), null);
  });

  // Antigravity reads workspace hooks from `.agents/hooks.json`, a named-hook
  // manifest (no top-level `hooks` key), and runs each command from that
  // file's directory, so the launcher path is relative to `.agents/`.
  it('builds Antigravity named hooks and emits them to .agents/hooks.json', () => {
    const manifest = buildAntigravityHooksManifest();
    assert.deepEqual(Object.keys(manifest), ['impeccable']);
    assert.equal(manifest.hooks, undefined);
    const [post] = manifest.impeccable.PostToolUse;
    assert.match(post.matcher, /write_to_file/);
    assert.match(post.matcher, /replace_file_content/);
    expectCommand(post.hooks[0].command, '../.agent/skills/impeccable/scripts');
    const [stop] = manifest.impeccable.Stop;
    expectCommand(stop.command, '../.agent/skills/impeccable/scripts');
    assert.equal(PROVIDERS.antigravity.hooksManifestDir, '.agents');
    const distDir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-agy-dist-'));
    try {
      createTransformer(PROVIDERS.antigravity)(readSourceFiles(REPO_ROOT).skills, distDir);
      const emitted = path.join(distDir, 'antigravity/.agents/hooks.json');
      assert.deepEqual(JSON.parse(fs.readFileSync(emitted, 'utf8')), manifest);
      assert.ok(!fs.existsSync(path.join(distDir, 'antigravity/.agent/hooks.json')), 'Antigravity never reads .agent/hooks.json');
    } finally {
      fs.rmSync(distDir, { recursive: true, force: true });
    }
  });

  // Hermes has no hook manifest; the design hook ships as a plugin payload.
  // Built into a temp dist because this suite runs before `bun run build` in CI.
  it('emits the Hermes design-hook plugin verbatim under .hermes/plugins/', () => {
    assert.equal(PROVIDERS.hermes.emitHooks, undefined);
    const distDir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-hermes-dist-'));
    try {
      createTransformer(PROVIDERS.hermes)(readSourceFiles(REPO_ROOT).skills, distDir);
      const pluginDir = path.join(distDir, 'hermes/.hermes/plugins/impeccable-design-hook');
      assert.deepEqual(fs.readdirSync(pluginDir).sort(), ['__init__.py', 'plugin.yaml']);
      for (const name of ['__init__.py', 'plugin.yaml']) {
        assert.equal(
          fs.readFileSync(path.join(pluginDir, name), 'utf8'),
          fs.readFileSync(path.join(REPO_ROOT, 'skill/hermes-plugin', name), 'utf8'),
        );
      }
      const manifest = fs.readFileSync(path.join(pluginDir, 'plugin.yaml'), 'utf8');
      assert.match(manifest, /^name: impeccable-design-hook$/m);
      assert.match(manifest, /^provides_hooks:\n  - transform_tool_result\n  - pre_verify$/m);
    } finally {
      fs.rmSync(distDir, { recursive: true, force: true });
    }
  });

  // Pi has no hook manifest either; the design hook ships as an extension
  // payload, in the subdirectory layout Pi discovers (`<name>/index.js`).
  it('emits the Pi design-hook extension verbatim under .pi/extensions/', () => {
    assert.equal(PROVIDERS.pi.emitHooks, undefined);
    const distDir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-pi-dist-'));
    try {
      createTransformer(PROVIDERS.pi)(readSourceFiles(REPO_ROOT).skills, distDir);
      const extensionDir = path.join(distDir, 'pi/.pi/extensions/impeccable-design-hook');
      assert.deepEqual(fs.readdirSync(extensionDir), ['index.js']);
      assert.equal(
        fs.readFileSync(path.join(extensionDir, 'index.js'), 'utf8'),
        fs.readFileSync(path.join(REPO_ROOT, 'skill/pi-extension/index.js'), 'utf8'),
      );
      assert.ok(fs.existsSync(path.join(distDir, 'pi/.pi/skills/impeccable/scripts/impeccable')), 'the launcher it runs ships beside it');
    } finally {
      fs.rmSync(distDir, { recursive: true, force: true });
    }
  });

  // DeepSeek Harness has no hook manifest either: its hook is an in-process
  // plugin bundle, so it ships inside the skill payload rather than beside it.
  // The bundle carries a nested locale/ directory, which the payload copier has
  // to preserve.
  it('emits the DSH design-hook bundle inside the skill payload', () => {
    assert.equal(PROVIDERS.dsh.emitHooks, undefined);
    const distDir = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-dsh-dist-'));
    try {
      createTransformer(PROVIDERS.dsh)(readSourceFiles(REPO_ROOT).skills, distDir);
      const pluginDir = path.join(distDir, 'dsh/.dsh/skills/impeccable/dsh-plugin');
      assert.deepEqual(fs.readdirSync(pluginDir).sort(), [
        'README.md', 'cordis.patch.yml', 'icon.svg', 'index.js', 'locale', 'package.json',
      ]);
      assert.deepEqual(fs.readdirSync(path.join(pluginDir, 'locale')), ['en.json']);

      const pkg = JSON.parse(fs.readFileSync(path.join(pluginDir, 'package.json'), 'utf8'));
      assert.equal(pkg.name, 'impeccable-design-hook');
      assert.equal(pkg.dsh.bundle.patch, './cordis.patch.yml');
      assert.equal(pkg.exports['./icon'], './icon.svg');

      const patch = fs.readFileSync(path.join(pluginDir, 'cordis.patch.yml'), 'utf8');
      assert.match(patch, /id: impeccable-design-hook/);
      assert.match(patch, /stopPass: true/);

      const locale = JSON.parse(fs.readFileSync(path.join(pluginDir, 'locale/en.json'), 'utf8'));
      assert.equal(locale.meta.title, 'Impeccable design hook');
      assert.equal(locale.meta.detail, 'README.md');
    } finally {
      fs.rmSync(distDir, { recursive: true, force: true });
    }
  });
});

// The tracked provider outputs are regenerated on main by the sync workflow
// (`bun run build:release`), never in a feature PR. Until that sync lands after
// the launcher swap, the tracked manifests still describe the Node scripts;
// gate these assertions on the synced launcher so a source-first branch is
// not red for output it is not allowed to stage.
const SYNCED = fs.existsSync(path.join(REPO_ROOT, '.claude/skills/impeccable/scripts/impeccable'));

describe('generated hook artifacts in repo', { skip: SYNCED ? false : 'generated provider output not yet synced (bun run build:release on main)' }, () => {
  for (const rel of [
    '.claude/settings.json',
    '.cursor/hooks.json',
    '.codex/hooks.json',
    '.github/hooks/impeccable.json',
  ]) {
    it(`${rel} exists and is valid JSON`, () => {
      const abs = path.join(REPO_ROOT, rel);
      assert.ok(fs.existsSync(abs), `${rel} missing - did you forget bun run build?`);
      assert.doesNotThrow(() => JSON.parse(fs.readFileSync(abs, 'utf8')));
    });
  }

  it('root hook manifests exactly match the hook builders', () => {
    assert.deepEqual(readJson('.claude/settings.json'), buildClaudeSettingsManifest());
    // Cursor moved from the preToolUse gate to postToolUse (#1061). The tracked
    // copy is regenerated by the sync after merge, so until then it may still
    // be the last release's gate manifest; anything else must match the builder.
    const cursor = readJson('.cursor/hooks.json');
    if (!cursor.hooks?.preToolUse) assert.deepEqual(cursor, buildCursorHooksManifest());
    assert.deepEqual(readJson('.codex/hooks.json'), buildCodexHooksManifest());
    assert.deepEqual(readJson('.github/hooks/impeccable.json'), buildGitHubHooksManifest());
  });

  it('Claude project settings reference the launcher in .claude/skills', () => {
    const manifest = readJson('.claude/settings.json');
    const handler = manifest.hooks.PostToolUse[0].hooks[0];

    expectCommand(handler.command, '.claude/skills/impeccable/scripts');
    assert.ok(fs.existsSync(path.join(REPO_ROOT, '.claude/skills/impeccable/scripts')));
  });

  it('Cursor project hooks reference the launcher in .cursor/skills', () => {
    // The tracked manifest is release output, regenerated after merge, so it
    // may still carry the retired preToolUse gate for one sync.
    const manifest = readJson('.cursor/hooks.json');
    const [event] = Object.keys(manifest.hooks);

    assert.equal(Object.keys(manifest.hooks).length, 1);
    assert.ok(['postToolUse', 'preToolUse'].includes(event), event);
    expectCommand(
      manifest.hooks[event][0].command,
      '.cursor/skills/impeccable/scripts',
      event === 'postToolUse' ? 'hook' : 'hook-before-edit',
    );
    assert.ok(fs.existsSync(path.join(REPO_ROOT, '.cursor/skills/impeccable/scripts/impeccable')));
    assert.equal(fs.existsSync(path.join(REPO_ROOT, '.cursor/skills/impeccable/scripts/hook-before-edit.mjs')), false);
  });

  it('Codex project hooks reference the launcher in the .codex skill payload', () => {
    // The committed `.codex/hooks.json` is the distribution artifact for a
    // `.codex`-directory install, whose skill payload lives at `.codex/skills/`
    // (issue: it previously hardcoded `.agents/skills`, so the guarded hook
    // no-opped on `.codex` installs). CLI installs that lay the skill down at
    // `.agents/skills` rewrite the command to that path at install time.
    const manifest = readJson('.codex/hooks.json');
    const handler = manifest.hooks.PostToolUse[0].hooks[0];

    expectCommand(handler.command, '.codex/skills/impeccable/scripts');
    assert.ok(!handler.command.includes('.agents/skills'));

    // The self-consistent Codex bundle at `dist/codex/.codex/skills/` is a build
    // artifact, not a tracked repo file; `bun run build` emits it and
    // build.test.js verifies it there. This suite runs before the build (CI's
    // `test:core` precedes the Build step), so it asserts only tracked outputs.

    // The repo ships the Codex skill payload at `.agents/skills` (the
    // layout CLI installs use, and where the rewritten command resolves).
    assert.ok(fs.existsSync(path.join(REPO_ROOT, '.agents/skills/impeccable/SKILL.md')));
    assert.ok(fs.existsSync(path.join(REPO_ROOT, '.agents/skills/impeccable/scripts')));
  });

  it('GitHub Copilot repo hooks reference the launcher in the .github skill payload', () => {
    const manifest = readJson('.github/hooks/impeccable.json');
    const entry = manifest.hooks.postToolUse[0];

    assert.equal(entry.matcher, 'edit|create|apply_patch');
    expectCommand(entry.bash, '.github/skills/impeccable/scripts');
    assert.ok(fs.existsSync(path.join(REPO_ROOT, '.github/skills/impeccable/SKILL.md')));
    assert.ok(fs.existsSync(path.join(REPO_ROOT, '.github/skills/impeccable/scripts')));
  });

  it('does not generate probe scripts into provider skill payloads', () => {
    for (const providerDir of ['.claude', '.cursor', '.agents', 'plugin']) {
      const probe = path.join(REPO_ROOT, providerDir, 'skills', 'impeccable', 'scripts', 'hook-probe.mjs');
      assert.equal(fs.existsSync(probe), false, `${providerDir} still has hook-probe.mjs`);
    }
  });

  it('does not generate stale Codex hook packaging artifacts', () => {
    for (const rel of [
      '.claude/hooks/hooks.json',
      '.agents/hooks',
      '.agents/plugins/marketplace.json',
      'plugin/.codex-plugin',
      'plugin/assets',
      'plugin-codex',
    ]) {
      assert.equal(fs.existsSync(path.join(REPO_ROOT, rel)), false, `${rel} should not exist`);
    }
  });

  it('packages the Claude design hook in the plugin via plugin-root paths', () => {
    const abs = path.join(REPO_ROOT, 'plugin/hooks/hooks.json');
    assert.ok(fs.existsSync(abs), 'plugin/hooks/hooks.json missing - did you forget bun run build:release?');

    const manifest = readJson('plugin/hooks/hooks.json');
    // The tracked copy holds the last released skill, and release.mjs refuses a
    // release while it differs from source, so it is not compared to the builder here.
    // Codex loads bundled plugin hooks from this same file and rejects any
    // top-level field other than `hooks` (issue #330).
    assert.equal(manifest.description, undefined);

    const handler = manifest.hooks.PostToolUse[0].hooks[0];
    assert.equal(manifest.hooks.PostToolUse[0].matcher, 'Edit|Write');
    // Resolves relative to the installed plugin, not a `.claude/skills/` layout.
    assert.ok(handler.command.includes('${CLAUDE_PLUGIN_ROOT}'),
      `plugin hook command must use $\{CLAUDE_PLUGIN_ROOT}: ${handler.command}`);
    assert.ok(!handler.command.includes('${CLAUDE_PROJECT_DIR}'),
      `plugin hook command must not use $\{CLAUDE_PROJECT_DIR}: ${handler.command}`);

    // Stop deep pass ships in the plugin manifest too, plugin-root-relative.
    const stop = manifest.hooks.Stop[0].hooks[0];
    assert.equal(stop.timeout, 30);
    assert.equal(stop.command, handler.command);

    // The script the plugin hook points at must ship inside the plugin payload.
    assert.ok(fs.existsSync(path.join(REPO_ROOT, 'plugin/skills/impeccable/scripts')));
  });

  it('generated skill payloads ship the executable launcher and no Node scripts', () => {
    for (const scriptDir of [
      '.claude/skills/impeccable/scripts',
      '.cursor/skills/impeccable/scripts',
      '.agents/skills/impeccable/scripts',
      'plugin/skills/impeccable/scripts',
    ]) {
      const abs = path.join(REPO_ROOT, scriptDir);
      const launcher = path.join(abs, 'impeccable');
      assert.ok(fs.existsSync(launcher), `launcher missing in ${scriptDir}`);
      if (process.platform !== 'win32') {
        assert.ok(fs.statSync(launcher).mode & 0o111, `launcher not executable in ${scriptDir}`);
      }
      assert.ok(fs.existsSync(path.join(abs, 'impeccable.cmd')), `impeccable.cmd missing in ${scriptDir}`);
      assert.ok(fs.existsSync(path.join(abs, 'VERSION')), `VERSION missing in ${scriptDir}`);
      assert.equal(fs.existsSync(path.join(abs, 'bin')), false, `${scriptDir} must stay launcher-only in git; binaries ship only in IMPECCABLE_BUNDLE_ENGINE=1 release zips`);
      const stray = fs.readdirSync(abs).filter((f) => f.endsWith('.mjs') || f === 'detector' || f === 'lib');
      assert.deepEqual(stray, [], `Node-era files still in ${scriptDir}`);
    }
  });
});
