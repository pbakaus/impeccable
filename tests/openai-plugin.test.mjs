import { afterEach, beforeEach, describe, it } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { stageOpenAIPlugin } from '../scripts/lib/openai-plugin.js';

function write(root, rel, contents) {
  const abs = path.join(root, rel);
  fs.mkdirSync(path.dirname(abs), { recursive: true });
  fs.writeFileSync(abs, contents);
}

describe('OpenAI plugin staging', () => {
  let root;
  let dist;

  beforeEach(() => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-openai-plugin-'));
    dist = path.join(root, 'dist');

    write(root, '.claude-plugin/plugin.json', JSON.stringify({
      name: 'impeccable',
      version: '3.9.1',
      author: {
        name: 'Paul Bakaus',
        email: 'paul@example.com',
      },
      homepage: 'https://impeccable.style',
      repository: 'https://github.com/pbakaus/impeccable',
    }));
    write(root, 'scripts/lib/assets/plugin-icon.png', 'icon');

    write(
      root,
      'dist/codex/.codex/skills/impeccable/SKILL.md',
      '---\nname: impeccable\n---\n\nUse $impeccable. Run .codex/skills/impeccable/scripts/context.mjs.\n',
    );
    write(
      root,
      'dist/codex/.codex/skills/impeccable/agents/openai.yaml',
      'interface:\n  display_name: Impeccable\n',
    );
    write(
      root,
      'dist/codex/.codex/skills/impeccable/agents/impeccable_asset_producer.toml',
      'name = "impeccable_asset_producer"\n',
    );

    // A Claude payload exists too. The OpenAI stage must never read it.
    write(
      root,
      'dist/claude-code/.claude/skills/impeccable/SKILL.md',
      '---\nname: impeccable\n---\n\nUse /impeccable. Run .claude/skills/impeccable/scripts/context.mjs.\n',
    );
  });

  afterEach(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it('packages the Codex skill, agents, manifest, and icon, with no bundled hook', () => {
    const pluginRoot = stageOpenAIPlugin(root, dist, { commandCount: 24 });
    const skill = fs.readFileSync(path.join(pluginRoot, 'skills/impeccable/SKILL.md'), 'utf8');
    const manifest = JSON.parse(fs.readFileSync(path.join(pluginRoot, '.codex-plugin/plugin.json'), 'utf8'));

    assert.match(skill, /\$impeccable/);
    assert.match(skill, /\.codex\/skills\/impeccable/);
    assert.doesNotMatch(skill, /(?:^|[\s`(])\/impeccable\b/m);
    assert.doesNotMatch(skill, /\.claude\/skills\/impeccable/);

    assert.ok(fs.existsSync(path.join(pluginRoot, 'skills/impeccable/agents/openai.yaml')));
    assert.ok(fs.existsSync(path.join(
      pluginRoot,
      'skills/impeccable/agents/impeccable_asset_producer.toml',
    )));
    assert.ok(fs.existsSync(path.join(pluginRoot, 'assets/icon.png')));

    assert.equal(manifest.skills, './skills/');
    assert.deepEqual(manifest.author, {
      name: 'Renaissance Geek Inc',
      url: 'https://impeccable.style',
    });
    assert.equal('email' in manifest.author, false);
    assert.equal(manifest.interface.shortDescription, 'Design and refine interfaces');
    assert.equal(manifest.interface.category, 'Creativity');
    assert.equal(manifest.interface.supportURL, 'https://github.com/pbakaus/impeccable/issues');
    assert.equal(manifest.interface.brandColorDark, '#E2AE38');
    assert.match(manifest.interface.longDescription, /24 focused design commands/);
    // OpenAI's review no longer accepts plugins that bundle hooks or declare interface.screenshots.
    assert.equal(fs.existsSync(path.join(pluginRoot, 'hooks')), false);
    assert.equal('hooks' in manifest, false);
    assert.equal('screenshots' in manifest.interface, false);
    assert.doesNotMatch(manifest.interface.longDescription, /as you work/);
  });

  it('launcher degrades gracefully on web sandbox when offline inside an OpenAI plugin', async () => {
    const { spawnSync } = await import('node:child_process');
    if (process.platform === 'win32') return;
    const pluginRoot = stageOpenAIPlugin(root, dist, { commandCount: 24 });
    const scriptsDir = path.join(pluginRoot, 'skills/impeccable/scripts');
    fs.mkdirSync(scriptsDir, { recursive: true });
    const launcherSrc = new URL('../skill/scripts/impeccable', import.meta.url);
    const launcherDst = path.join(scriptsDir, 'impeccable');
    fs.copyFileSync(launcherSrc, launcherDst);
    fs.chmodSync(launcherDst, 0o755);
    fs.writeFileSync(path.join(scriptsDir, 'VERSION'), '9.9.9\n');
    fs.writeFileSync(path.join(scriptsDir, 'engine-checksums.txt'), '');

    const sandboxEnv = {
      PATH: '/usr/bin:/bin',
      HOME: '/tmp',
      IMPECCABLE_HOME: path.join(root, 'empty-cache'),
      IMPECCABLE_DOWNLOAD_BASE: 'http://127.0.0.1:1',
    };
    const ctxRes = spawnSync('sh', [launcherDst, 'context'], { env: sandboxEnv, encoding: 'utf8' });
    assert.equal(ctxRes.status, 0, ctxRes.stderr);
    assert.match(ctxRes.stdout, /OPENAI_PLUGIN_WEB/);
    assert.match(ctxRes.stdout, /CONTEXT_NOT_LOADED/);
    assert.match(ctxRes.stdout, /PRODUCT\.md/);
    assert.doesNotMatch(ctxRes.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);
    assert.equal(ctxRes.stderr, '');

    for (const verb of ['live', 'generate', 'shot', 'loop', 'hooks']) {
      const res = spawnSync('sh', [launcherDst, verb], { env: sandboxEnv, encoding: 'utf8' });
      assert.equal(res.status, 0, `${verb}: ${res.stderr}`);
      assert.match(res.stdout, /requires a local computer/, verb);
    }
  });

  it('launcher offers local Codex hooks once, rejects dangling 4.3.1 hooks, remembers decline, and uninstalls cleanly', async () => {
    const { spawnSync } = await import('node:child_process');
    if (process.platform !== 'darwin') return;
    const pluginRoot = stageOpenAIPlugin(root, dist, { commandCount: 24 });
    const scriptsDir = path.join(pluginRoot, 'skills/impeccable/scripts');
    fs.mkdirSync(scriptsDir, { recursive: true });
    const launcherSrc = new URL('../skill/scripts/impeccable', import.meta.url);
    const launcherDst = path.join(scriptsDir, 'impeccable');
    fs.copyFileSync(launcherSrc, launcherDst);
    fs.chmodSync(launcherDst, 0o755);
    fs.writeFileSync(path.join(scriptsDir, 'VERSION'), '9.9.9\n');
    fs.writeFileSync(path.join(scriptsDir, 'engine-checksums.txt'), '');

    const fakeHome = path.join(root, 'user-home');
    const codexHome = path.join(fakeHome, '.codex');
    const impHome = path.join(fakeHome, '.impeccable');
    const toolsDir = path.join(root, 'tools');
    const projectDir = path.join(root, 'project');
    fs.mkdirSync(codexHome, { recursive: true });
    fs.mkdirSync(impHome, { recursive: true });
    fs.mkdirSync(toolsDir, { recursive: true });
    fs.mkdirSync(projectDir, { recursive: true });
    fs.writeFileSync(path.join(codexHome, 'config.toml'), 'model = "gpt-5"\n');
    // Stub npx + symlink real node onto PATH
    fs.writeFileSync(path.join(toolsDir, 'npx'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
    fs.symlinkSync(process.execPath, path.join(toolsDir, 'node'));

    const localEnv = {
      PATH: `${toolsDir}:/usr/bin:/bin`,
      HOME: fakeHome,
      CODEX_HOME: codexHome,
      IMPECCABLE_HOME: impHome,
      IMPECCABLE_DOWNLOAD_BASE: 'http://127.0.0.1:1',
    };

    // 1. Read-only / networkless local Codex sandbox without cached engine -> clean offer + direct-read note
    const offerRes = spawnSync('sh', [launcherDst, 'context'], { cwd: projectDir, env: localEnv, encoding: 'utf8' });
    assert.equal(offerRes.status, 0, offerRes.stderr);
    assert.match(offerRes.stdout, /LOCAL_CODEX_SANDBOX/);
    assert.match(offerRes.stdout, /CONTEXT_NOT_LOADED/);
    assert.match(offerRes.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);
    assert.match(offerRes.stdout, /npx -y impeccable@3\.9\.1 hooks install-codex/);
    assert.match(offerRes.stdout, /hooks uninstall-codex/);
    assert.match(offerRes.stdout, /hooks decline-codex-offer/);

    // 2. Cached 0.1.41-style engine -> strips old wiring/hook-nag hints and ensures MANUAL_DETECTOR_REQUIRED + offer
    const stubDir = path.join(scriptsDir, 'bin', `darwin-${process.arch === 'arm64' ? 'arm64' : 'x64'}`);
    fs.mkdirSync(stubDir, { recursive: true });
    const stubBin = path.join(stubDir, 'impeccable');
    fs.writeFileSync(
      stubBin,
      '#!/bin/sh\nif [ "$1" = engine-probe ]; then echo "impeccable-engine 9.9.9"; exit 0; fi\necho "RESOLVED_CONTEXT: {}"\necho "MANUAL_DETECTOR_REQUIRED: No automatic Impeccable design hook is active this session. Check or repair .codex/hooks.json wiring with \\`impeccable hooks status\\` or \\`impeccable hooks on\\`. Once changed web UI edits finish, run detect."\n',
      { mode: 0o755 },
    );
    const wrappedRes = spawnSync('sh', [launcherDst, 'context'], { cwd: projectDir, env: localEnv, encoding: 'utf8' });
    assert.equal(wrappedRes.status, 0, wrappedRes.stderr);
    assert.match(wrappedRes.stdout, /RESOLVED_CONTEXT/);
    assert.match(wrappedRes.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);
    assert.match(wrappedRes.stdout, /MANUAL_DETECTOR_REQUIRED/);
    assert.doesNotMatch(wrappedRes.stdout, /Check or repair \.codex\/hooks\.json wiring/);
    assert.doesNotMatch(wrappedRes.stdout, /No automatic Impeccable design hook is active this session/);

    // 2a. Engine that emits no MANUAL_DETECTOR_REQUIRED (e.g. 0.1.41 source provider) still gets MANUAL_DETECTOR_REQUIRED
    const quietBin = path.join(root, 'quiet-engine');
    fs.writeFileSync(quietBin, '#!/bin/sh\necho "RESOLVED_CONTEXT: {}"\n', { mode: 0o755 });
    const quietOfferRes = spawnSync('sh', [launcherDst, 'context'], {
      cwd: projectDir,
      env: { ...localEnv, IMPECCABLE_BIN: quietBin },
      encoding: 'utf8',
    });
    assert.equal(quietOfferRes.status, 0, quietOfferRes.stderr);
    assert.match(quietOfferRes.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);
    assert.match(quietOfferRes.stdout, /MANUAL_DETECTOR_REQUIRED/);

    // 2b. IMPECCABLE_BIN pointing at a 0.1.41-style engine still goes through plugin wrapping (no bypass)
    const envBinRes = spawnSync('sh', [launcherDst, 'context'], {
      cwd: projectDir,
      env: { ...localEnv, IMPECCABLE_BIN: stubBin },
      encoding: 'utf8',
    });
    assert.equal(envBinRes.status, 0, envBinRes.stderr);
    assert.match(envBinRes.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);
    assert.doesNotMatch(envBinRes.stdout, /Check or repair \.codex\/hooks\.json wiring/);

    // 3. Dangling 4.3.1 hook path with SPACES in hooks.json -> still offers repair (not falsely live)
    const hooksJson = path.join(codexHome, 'hooks.json');
    fs.writeFileSync(hooksJson, JSON.stringify({
      hooks: {
        PostToolUse: [
          { matcher: 'Edit', hooks: [{ type: 'command', command: 'echo user-hook' }] },
          {
            matcher: 'Edit|Write',
            hooks: [{ type: 'command', command: `[ ! -f "${root}/Paul Bakaus/deleted-4.3.1/skills/impeccable/scripts/impeccable" ] || "${root}/Paul Bakaus/deleted-4.3.1/skills/impeccable/scripts/impeccable" hook` }],
          },
        ],
      },
    }, null, 2));
    const danglingRes = spawnSync('sh', [launcherDst, 'context'], { cwd: projectDir, env: localEnv, encoding: 'utf8' });
    assert.equal(danglingRes.status, 0, danglingRes.stderr);
    assert.match(danglingRes.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);

    // 4. --help never mutates; decline remembers "no" without npx on PATH, and still keeps MANUAL_DETECTOR_REQUIRED
    const noNpxDir = path.join(root, 'node-only-tools');
    fs.mkdirSync(noNpxDir, { recursive: true });
    fs.symlinkSync(process.execPath, path.join(noNpxDir, 'node'));
    const noNpxEnv = { ...localEnv, PATH: `${noNpxDir}:/usr/bin:/bin` };
    const decHelp = spawnSync('sh', [launcherDst, 'hooks', 'decline-codex-offer', '--help'], { cwd: projectDir, env: noNpxEnv, encoding: 'utf8' });
    assert.equal(decHelp.status, 0, decHelp.stderr);
    assert.match(decHelp.stdout, /Usage:/);
    assert.equal(fs.existsSync(path.join(impHome, 'codex-plugin-hooks.json')), false);
    const unHelp = spawnSync('sh', [launcherDst, 'hooks', 'uninstall-codex', '--help'], { cwd: projectDir, env: noNpxEnv, encoding: 'utf8' });
    assert.equal(unHelp.status, 0, unHelp.stderr);
    assert.match(unHelp.stdout, /Usage:/);
    assert.ok(fs.readFileSync(hooksJson, 'utf8').includes('deleted-4.3.1'));

    const decRes = spawnSync('sh', [launcherDst, 'hooks', 'decline-codex-offer'], { cwd: projectDir, env: noNpxEnv, encoding: 'utf8' });
    assert.equal(decRes.status, 0, decRes.stderr);
    assert.ok(fs.existsSync(path.join(impHome, 'codex-plugin-hooks.json')));
    const afterDecline = spawnSync('sh', [launcherDst, 'context'], {
      cwd: projectDir,
      env: { ...localEnv, IMPECCABLE_BIN: quietBin },
      encoding: 'utf8',
    });
    assert.equal(afterDecline.status, 0, afterDecline.stderr);
    assert.doesNotMatch(afterDecline.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);
    assert.match(afterDecline.stdout, /MANUAL_DETECTOR_REQUIRED/);
    fs.unlinkSync(path.join(impHome, 'codex-plugin-hooks.json'));

    // 5. Live wired hooks.json -> suppresses offer
    fs.writeFileSync(hooksJson, JSON.stringify({
      hooks: {
        PostToolUse: [
          { matcher: 'Edit', hooks: [{ type: 'command', command: 'echo user-hook' }] },
          {
            matcher: 'Edit|Write',
            hooks: [{ type: 'command', command: `[ ! -f "${launcherDst}" ] || "${launcherDst}" hook` }],
          },
        ],
      },
    }, null, 2));
    const wiredRes = spawnSync('sh', [launcherDst, 'context'], { cwd: projectDir, env: localEnv, encoding: 'utf8' });
    assert.equal(wiredRes.status, 0, wiredRes.stderr);
    assert.doesNotMatch(wiredRes.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);

    // 6. hooks uninstall-codex strips Impeccable hooks while preserving user hooks, even without npx on PATH
    const unRes = spawnSync('sh', [launcherDst, 'hooks', 'uninstall-codex'], { cwd: projectDir, env: noNpxEnv, encoding: 'utf8' });
    assert.equal(unRes.status, 0, unRes.stderr);
    assert.match(unRes.stdout, /Removed Impeccable design hooks/);
    const remaining = JSON.parse(fs.readFileSync(hooksJson, 'utf8'));
    assert.equal(remaining.hooks.PostToolUse.length, 1);
    assert.equal(remaining.hooks.PostToolUse[0].hooks[0].command, 'echo user-hook');

    const unRes2 = spawnSync('sh', [launcherDst, 'hooks', 'uninstall-codex'], { cwd: projectDir, env: localEnv, encoding: 'utf8' });
    assert.equal(unRes2.status, 0, unRes2.stderr);
    assert.match(unRes2.stdout, /No Impeccable design hooks found/);

    // 7. Non-local host WITH an installed engine (e.g. Linux desktop or Mac without npx/config.toml)
    //    still runs the engine for PRODUCT.md/DESIGN.md context and local verbs, without offering hooks.
    const nonLocalNoNpx = spawnSync('sh', [launcherDst, 'context'], {
      cwd: projectDir,
      env: { PATH: '/usr/bin:/bin', HOME: fakeHome, CODEX_HOME: codexHome, IMPECCABLE_HOME: impHome },
      encoding: 'utf8',
    });
    assert.equal(nonLocalNoNpx.status, 0, nonLocalNoNpx.stderr);
    assert.match(nonLocalNoNpx.stdout, /RESOLVED_CONTEXT/);
    assert.match(nonLocalNoNpx.stdout, /OPENAI_PLUGIN_WEB/);
    assert.doesNotMatch(nonLocalNoNpx.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);
    assert.doesNotMatch(nonLocalNoNpx.stdout, /Check or repair \.codex\/hooks\.json wiring/);
    assert.doesNotMatch(nonLocalNoNpx.stdout, /No automatic Impeccable design hook is active this session/);

    const liveWithEngine = spawnSync('sh', [launcherDst, 'live'], {
      cwd: projectDir,
      env: { PATH: '/usr/bin:/bin', HOME: fakeHome, CODEX_HOME: codexHome, IMPECCABLE_HOME: impHome },
      encoding: 'utf8',
    });
    assert.equal(liveWithEngine.status, 0, liveWithEngine.stderr);
    assert.doesNotMatch(liveWithEngine.stdout, /requires a local computer/);

    // 8. Confirmed web sandbox WITHOUT an engine falls back without attempting network,
    //    while a real computer whose download fails surfaces the real error on `live`.
    fs.rmSync(stubDir, { recursive: true, force: true });
    const webForced = spawnSync('sh', [launcherDst, 'context'], {
      cwd: projectDir,
      env: { ...localEnv, CHATGPT_SANDBOX: '1' },
      encoding: 'utf8',
    });
    assert.equal(webForced.status, 0, webForced.stderr);
    assert.match(webForced.stdout, /OPENAI_PLUGIN_WEB/);
    assert.doesNotMatch(webForced.stdout, /OPENAI_PLUGIN_LOCAL_HOOKS_OFFER/);

    const realMachineDownloadFail = spawnSync('sh', [launcherDst, 'live'], {
      cwd: projectDir,
      env: {
        PATH: '/usr/bin:/bin',
        HOME: fakeHome,
        CODEX_HOME: codexHome,
        IMPECCABLE_HOME: impHome,
        IMPECCABLE_DOWNLOAD_BASE: 'http://127.0.0.1:1',
      },
      encoding: 'utf8',
    });
    assert.equal(realMachineDownloadFail.status, 127);
    assert.doesNotMatch(realMachineDownloadFail.stdout, /requires a local computer/);
    assert.match(realMachineDownloadFail.stderr, /no checksum|could not download|refusing/i);
  });
});

describe('OpenAI plugin release step', () => {
  it('reminds a skill release to upload the ChatGPT package (#1023)', () => {
    const release = fs.readFileSync(new URL('../scripts/release.mjs', import.meta.url), 'utf8');
    const skill = release.match(/\n  skill: \{([\s\S]*?)\n  \},/)?.[1] ?? '';
    const hint = skill.match(/postReleaseHint:\s*\n?\s*(['`])([\s\S]*?)\1,/)?.[2] ?? '';
    assert.match(hint, /dist\/openai-plugin\.zip/);
    assert.match(hint, /docs\/openai-plugin-submission\.md/);
  });
});
