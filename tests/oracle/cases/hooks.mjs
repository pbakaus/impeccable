/**
 * `impeccable hook`, `hook-before-edit`, `hook-admin` corpus.
 * Workspace: hook-project (package.json, PRODUCT.md web, UI files with and
 * without findings); hook-umbrella (a plain folder holding the projects
 * site/ and app/, for Stop from a cwd above them). Multi-step cases share
 * one staged workspace so the session cache carries between steps.
 */

import fs from 'node:fs';

const WS = '<WS>';
const CACHE_FILES = ['.impeccable/**', '.claude/settings.local.json', '.codex/hooks.json', '.cursor/hooks.json', '.github/hooks/impeccable.json'];

const claudeEdit = (file, extra = {}) => ({
  session_id: 's1', cwd: WS, hook_event_name: 'PostToolUse', tool_name: 'Edit',
  tool_input: { file_path: `${WS}/${file}` }, ...extra,
});
const stop = (extra = {}) => ({ session_id: 's1', cwd: WS, hook_event_name: 'Stop', stop_hook_active: false, ...extra });

export default [
  {
    id: 'hook-stop-baseline-new-finding', workspace: 'hook-project', files: CACHE_FILES,
    normalize: [['("stopBaseline":\\{"version":1,"engine":")[^"]+', 'g', '$1<ENGINE_VERSION>']],
    setup(ws) {
      fs.writeFileSync(`${ws}/src/new.css`, '.card { border-left: 4px solid #6366f1; border-radius: 8px; }\n');
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/new.css', {
        tool_name: 'Write',
        tool_response: {
          type: 'create', filePath: `${WS}/src/new.css`, originalFile: null,
          content: '.card { border-left: 4px solid #6366f1; border-radius: 8px; }\n',
        },
      }) },
      { verb: 'hook', stdin: stop() },
    ],
  },
  {
    id: 'hook-stop-baseline-import-only', workspace: 'hook-project', files: CACHE_FILES,
    normalize: [['("stopBaseline":\\{"version":1,"engine":")[^"]+', 'g', '$1<ENGINE_VERSION>']],
    setup(ws) {
      fs.writeFileSync(`${ws}/src/report.ts`, "const report = `<style>body { font-family: Fraunces; }</style>`;\n");
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/report.ts', {
        tool_response: {
          filePath: `${WS}/src/report.ts`,
          originalFile: "import dead from 'dead';\nconst report = `<style>body { font-family: Fraunces; }</style>`;\n",
          oldString: "import dead from 'dead';\n", newString: '', replaceAll: false, userModified: false,
        },
      }) },
      { verb: 'hook', stdin: stop() },
    ],
  },
  // A DESIGN.md that declares a purple switches ai-color-palette's purple
  // forms off for the project's edits too (corpus decision
  // r3-23-ai-color-palette-brand-hue); without one the Stop review reports
  // the purple heading.
  ...['purple', 'none'].map((design) => ({
    id: `hook-stop-purple-heading-design-${design}`, workspace: 'hook-project', files: CACHE_FILES,
    normalize: [['("stopBaseline":\\{"version":1,"engine":")[^"]+', 'g', '$1<ENGINE_VERSION>']],
    setup(ws) {
      if (design === 'purple') {
        fs.writeFileSync(`${ws}/DESIGN.md`, '---\ncolors:\n  primary: "#6d28d9"\n---\n# Brand\n');
      }
      fs.writeFileSync(`${ws}/src/Hero.tsx`, 'export const Hero = () => <h1 className="text-purple-700 text-5xl">Featured</h1>;\n');
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/Hero.tsx', {
        tool_name: 'Write',
        tool_response: {
          type: 'create', filePath: `${WS}/src/Hero.tsx`, originalFile: null,
          content: 'export const Hero = () => <h1 className="text-purple-700 text-5xl">Featured</h1>;\n',
        },
      }) },
      { verb: 'hook', stdin: stop() },
    ],
  })),
  // REN-2921: Stop reports only files THIS session edited (never other sessions'
  // writes in a shared checkout), drops [attribution unknown], skips design-system
  // rules on non-UI files, and emits the stale-sidecar notice at most once.
  {
    id: 'hook-stop-session-only-no-discovery', workspace: 'hook-project', files: CACHE_FILES,
    setup(ws) {
      fs.mkdirSync(`${ws}/src/pipeline`, { recursive: true });
      fs.writeFileSync(`${ws}/src/other.css`, '.card { border-left: 4px solid #6366f1; border-radius: 8px; }\n');
      fs.writeFileSync(`${ws}/src/pipeline/token-pairing.ts`, "export const swatch = '#ff00aa';\n");
      fs.writeFileSync(`${ws}/src/mine.css`, '.card { border-left: 4px solid #6366f1; border-radius: 8px; }\n');
    },
    steps: [
      { verb: 'hook', stdin: stop({ session_id: '019a0000-0000-7000-8000-000000000001' }) },
      { verb: 'hook', stdin: claudeEdit('src/mine.css', { session_id: '019a0000-0000-7000-8000-000000000001' }) },
      { verb: 'hook', stdin: stop({ session_id: '019a0000-0000-7000-8000-000000000001' }) },
      { verb: 'hook', stdin: stop({ session_id: '019a0000-0000-7000-8000-000000000001' }) },
    ],
  },
  {
    id: 'hook-design-system-skips-non-ui', workspace: 'hook-project', files: CACHE_FILES,
    setup(ws) {
      fs.mkdirSync(`${ws}/.impeccable`, { recursive: true });
      fs.mkdirSync(`${ws}/src/pipeline`, { recursive: true });
      fs.mkdirSync(`${ws}/tests`, { recursive: true });
      fs.writeFileSync(`${ws}/package.json`, JSON.stringify({ name: 'ui-app', dependencies: { react: '19.0.0' } }) + '\n');
      fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ detector: { advisoryRules: 'include' } }) + '\n');
      fs.writeFileSync(`${ws}/DESIGN.md`, '---\ncolors:\n  primary: "#112233"\n---\n');
      fs.writeFileSync(`${ws}/.impeccable/design.json`, '{}\n');
      fs.utimesSync(`${ws}/.impeccable/design.json`, 1600000000, 1600000000);
      fs.writeFileSync(`${ws}/src/pipeline/token-pairing.ts`, "export const swatch = '#ff00aa';\n");
      fs.writeFileSync(`${ws}/tests/hillclimb.test.ts`, "export const html = `<div style=\"color: #ff00aa\">x</div>`;\n");
      fs.writeFileSync(`${ws}/src/a.css`, '.a { color: #ff00aa; }\n');
      fs.writeFileSync(`${ws}/src/b.css`, '.b { color: #ee11bb; }\n');
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/pipeline/token-pairing.ts') },
      { verb: 'hook', stdin: claudeEdit('tests/hillclimb.test.ts') },
      { verb: 'hook', stdin: claudeEdit('src/a.css') },
      { verb: 'hook', stdin: claudeEdit('src/b.css') },
    ],
  },
  // REN-3039: Design hook second climb — report only what the edit touched/caused,
  // say nothing on a clean edit, and keep catching newly introduced slop.
  {
    id: 'hook-ren-3039-html-headline-edit-silent', workspace: 'hook-project', files: CACHE_FILES,
    normalize: [['("stopBaseline":\\{"version":1,"engine":")[^"]+', 'g', '$1<ENGINE_VERSION>']],
    setup(ws) {
      fs.writeFileSync(
        `${ws}/src/hero.html`,
        [
          '<!doctype html>',
          '<html><head><meta charset="utf-8"><title>Flowly</title>',
          '<style>',
          '  body { font-family: Inter, sans-serif; background: #000; color: #fff; margin: 48px; }',
          '  h1 { background: linear-gradient(135deg, #667eea, #764ba2); -webkit-background-clip: text; color: transparent; font-size: 72px; }',
          '  .card { border-radius: 24px; border-left: 4px solid #8b5cf6; box-shadow: 0 0 40px #8b5cf6; }',
          '  .card p { color: #666; }',
          '  button { background: linear-gradient(90deg, #8b5cf6, #ec4899); color: #fff; border: 0; padding: 12px 20px; }',
          '</style></head>',
          '<body>',
          '<h1>Ship faster with less noise</h1>',
          '<div class="card"><p>Everything your team needs, in one place.</p><button>Get started</button></div>',
          '</body></html>',
          '',
        ].join('\n'),
      );
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/hero.html', {
        tool_response: {
          filePath: `${WS}/src/hero.html`,
          originalFile: [
            '<!doctype html>',
            '<html><head><meta charset="utf-8"><title>Flowly</title>',
            '<style>',
            '  body { font-family: Inter, sans-serif; background: #000; color: #fff; margin: 48px; }',
            '  h1 { background: linear-gradient(135deg, #667eea, #764ba2); -webkit-background-clip: text; color: transparent; font-size: 72px; }',
            '  .card { border-radius: 24px; border-left: 4px solid #8b5cf6; box-shadow: 0 0 40px #8b5cf6; }',
            '  .card p { color: #666; }',
            '  button { background: linear-gradient(90deg, #8b5cf6, #ec4899); color: #fff; border: 0; padding: 12px 20px; }',
            '</style></head>',
            '<body>',
            '<h1>Supercharge your workflow</h1>',
            '<div class="card"><p>Everything your team needs, in one place.</p><button>Get started</button></div>',
            '</body></html>',
            '',
          ].join('\n'),
          oldString: '<h1>Supercharge your workflow</h1>',
          newString: '<h1>Ship faster with less noise</h1>',
          replaceAll: false,
          userModified: false,
        },
      }) },
      { verb: 'hook', stdin: stop() },
      { verb: 'detect', args: ['--json', 'src/hero.html'] },
    ],
  },
  {
    id: 'hook-ren-3039-html-edit-introduces-slop', workspace: 'hook-project', files: CACHE_FILES,
    normalize: [['("stopBaseline":\\{"version":1,"engine":")[^"]+', 'g', '$1<ENGINE_VERSION>']],
    setup(ws) {
      fs.writeFileSync(
        `${ws}/src/hero.html`,
        [
          '<!doctype html>',
          '<html><head><meta charset="utf-8"><title>Flowly</title>',
          '<style>',
          '  body { font-family: Inter, sans-serif; background: #000; color: #fff; margin: 48px; }',
          '  h1 { background: linear-gradient(135deg, #667eea, #764ba2); -webkit-background-clip: text; color: transparent; font-size: 72px; }',
          '  .card { border-radius: 24px; border-left: 4px solid #8b5cf6; box-shadow: 0 0 40px #8b5cf6; }',
          '  .card p { color: #666; }',
          '  button { background: linear-gradient(90deg, #8b5cf6, #ec4899); color: #fff; border: 0; padding: 12px 20px; }',
          '</style></head>',
          '<body>',
          '<h1>Ship faster with less noise</h1>',
          '<p style="color: #444; background: #333">Built for fast teams.</p>',
          '<div class="card"><p>Everything your team needs, in one place.</p><button>Get started</button></div>',
          '</body></html>',
          '',
        ].join('\n'),
      );
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/hero.html', {
        tool_response: {
          filePath: `${WS}/src/hero.html`,
          originalFile: [
            '<!doctype html>',
            '<html><head><meta charset="utf-8"><title>Flowly</title>',
            '<style>',
            '  body { font-family: Inter, sans-serif; background: #000; color: #fff; margin: 48px; }',
            '  h1 { background: linear-gradient(135deg, #667eea, #764ba2); -webkit-background-clip: text; color: transparent; font-size: 72px; }',
            '  .card { border-radius: 24px; border-left: 4px solid #8b5cf6; box-shadow: 0 0 40px #8b5cf6; }',
            '  .card p { color: #666; }',
            '  button { background: linear-gradient(90deg, #8b5cf6, #ec4899); color: #fff; border: 0; padding: 12px 20px; }',
            '</style></head>',
            '<body>',
            '<h1>Supercharge your workflow</h1>',
            '<div class="card"><p>Everything your team needs, in one place.</p><button>Get started</button></div>',
            '</body></html>',
            '',
          ].join('\n'),
          oldString: '<h1>Supercharge your workflow</h1>',
          newString: '<h1>Ship faster with less noise</h1>\n<p style="color: #444; background: #333">Built for fast teams.</p>',
          replaceAll: false,
          userModified: false,
        },
      }) },
      { verb: 'hook', stdin: stop() },
    ],
  },
  {
    id: 'hook-ren-3039-html-edit-triggers-whole-file-rule', workspace: 'hook-project', files: CACHE_FILES,
    normalize: [['("stopBaseline":\\{"version":1,"engine":")[^"]+', 'g', '$1<ENGINE_VERSION>']],
    setup(ws) {
      fs.writeFileSync(
        `${ws}/src/pricing.html`,
        [
          '<!doctype html>',
          '<html><head><meta charset="utf-8"><title>Pricing</title>',
          '<style>',
          '  body { font-family: Inter, sans-serif; font-size: 16px; line-height: 1.5; margin: 40px; }',
          '  .card { border: 1px solid #ccc; padding: 16px; width: 280px; }',
          '</style></head>',
          '<body><div class="card"><h2>Pro</h2><p>$20 a month</p></div></body></html>',
          '',
        ].join('\n'),
      );
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/pricing.html', {
        tool_response: {
          filePath: `${WS}/src/pricing.html`,
          originalFile: [
            '<!doctype html>',
            '<html><head><meta charset="utf-8"><title>Pricing</title>',
            '<style>',
            '  body { font: 16px/1.5 system-ui; margin: 40px; }',
            '  .card { border: 1px solid #ccc; padding: 16px; width: 280px; }',
            '</style></head>',
            '<body><div class="card"><h2>Pro</h2><p>$20 a month</p></div></body></html>',
            '',
          ].join('\n'),
          oldString: '  body { font: 16px/1.5 system-ui; margin: 40px; }',
          newString: '  body { font-family: Inter, sans-serif; font-size: 16px; line-height: 1.5; margin: 40px; }',
          replaceAll: false,
          userModified: false,
        },
      }) },
      { verb: 'hook', stdin: stop() },
    ],
  },
  // --- hook.mjs: per-edit ---
  { id: 'hook-edit-tsx-fresh', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.tsx'), files: CACHE_FILES },
  { id: 'hook-edit-css-fresh', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.module.css'), files: CACHE_FILES },
  { id: 'hook-edit-html-fresh', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/page.html'), files: CACHE_FILES },
  // The edit hook never decodes an image (#560): white copy on an uncached
  // light photo gets no sampled verdict from the hook, `detect` samples the
  // photo and writes the sample cache under the isolated home, and the
  // next hook run takes the verdict from that cache without opening the
  // image.
  {
    id: 'hook-edit-html-image-cache', workspace: 'hook-project', files: CACHE_FILES,
    setup(ws) {
      fs.copyFileSync(new URL('../../fixtures/antipatterns/sampled-images/light.png', import.meta.url), `${ws}/src/hero.png`);
      fs.writeFileSync(`${ws}/src/hero.html`, '<!doctype html><html><head><style>.hero{background:url(hero.png);padding:24px} p{color:#fdfdfd}</style></head><body><div class="hero"><p>White copy on a light photo</p></div></body></html>\n');
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/hero.html') },
      { verb: 'detect', args: ['src/hero.html'] },
      { verb: 'hook', stdin: claudeEdit('src/hero.html') },
    ],
  },
  { id: 'hook-edit-clean-tsx', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Clean.tsx'), files: CACHE_FILES },
  { id: 'hook-edit-non-ui-ts', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/util.ts'), files: CACHE_FILES },
  { id: 'hook-edit-missing-file', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/nope.tsx'), files: CACHE_FILES },
  { id: 'hook-edit-outside-project', verb: 'hook', workspace: 'hook-project', stdin: { ...claudeEdit('x'), tool_input: { file_path: '<REPO>/tests/fixtures/antipatterns/blinking-cursor.html' } }, files: CACHE_FILES },
  { id: 'hook-edit-sensitive', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('.env.local'), files: CACHE_FILES },
  { id: 'hook-edit-generated', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('dist/bundle.css'), files: CACHE_FILES },
  { id: 'hook-edit-write-tool', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.tsx', { tool_name: 'Write' }), files: CACHE_FILES },
  { id: 'hook-edit-multiedit', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.tsx', { tool_name: 'MultiEdit' }), files: CACHE_FILES },
  { id: 'hook-edit-no-file-path', verb: 'hook', workspace: 'hook-project', stdin: { session_id: 's1', cwd: WS, hook_event_name: 'PostToolUse', tool_name: 'Edit', tool_input: {} }, files: CACHE_FILES },
  { id: 'hook-stdin-empty', verb: 'hook', workspace: 'hook-project', stdin: '', files: CACHE_FILES },
  { id: 'hook-stdin-malformed', verb: 'hook', workspace: 'hook-project', stdin: '{not json', files: CACHE_FILES },
  { id: 'hook-stdin-array', verb: 'hook', workspace: 'hook-project', stdin: '[1,2]', files: CACHE_FILES },
  { id: 'hook-env-disabled', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.tsx'), env: { IMPECCABLE_HOOK_DISABLED: '1' }, files: CACHE_FILES },
  { id: 'hook-env-reentrant', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.tsx'), env: { IMPECCABLE_HOOK_DEPTH: '1' }, files: CACHE_FILES },
  { id: 'hook-env-quiet', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.tsx'), env: { IMPECCABLE_HOOK_QUIET: '1' }, files: CACHE_FILES },
  { id: 'hook-harness-github-edit', verb: 'hook', workspace: 'hook-project', stdin: { sessionId: 'g1', cwd: WS, toolName: 'edit', toolArgs: JSON.stringify({ path: 'src/components/Card.module.css', old_str: 'a', new_str: 'b' }) }, files: CACHE_FILES },
  { id: 'hook-harness-github-apply-patch', verb: 'hook', workspace: 'hook-project', stdin: { sessionId: 'g1', cwd: WS, toolName: 'apply_patch', toolArgs: '*** Begin Patch\n*** Update File: src/components/Card.module.css\n@@\n-x\n+y\n*** End Patch' }, files: CACHE_FILES },
  { id: 'hook-harness-codex-apply-patch', verb: 'hook', workspace: 'hook-project', stdin: { session_id: 'c1', cwd: WS, hook_event_name: 'PostToolUse', tool_name: 'apply_patch', tool_input: { command: '*** Begin Patch\n*** Update File: src/components/Card.module.css\n@@\n-x\n+y\n*** End Patch' } }, files: CACHE_FILES },
  { id: 'hook-harness-cursor-shaped', verb: 'hook', workspace: 'hook-project', stdin: { conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/components/Card.module.css' } }, files: CACHE_FILES },
  // The envelope Cursor 3.21 sends on postToolUse for an agent file edit
  // (cursor-agent-exec): every edit is `tool_name: "Write"` with
  // `tool_input: { file_path, content }`; the reply is `additional_context`.
  {
    id: 'hook-harness-cursor-post-tool-use', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    stdin: {
      conversation_id: 'cv1', generation_id: 'g1', session_id: 'cv1', hook_event_name: 'postToolUse',
      cursor_version: '3.21.18', workspace_roots: [WS], user_email: null, transcript_path: null, model: 'composer-2',
      tool_name: 'Write', tool_input: { file_path: `${WS}/src/components/Card.module.css`, content: '' },
      tool_output: '{}', duration: 12, tool_use_id: 't1',
    },
  },
  // Two Impeccable hooks for one edit (a plugin's and the project's): the
  // second invocation of the same tool call finds the claim and stays silent;
  // the next tool call scans again.
  {
    id: 'hook-duplicate-event-scans-once', workspace: 'hook-project', files: CACHE_FILES,
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/components/Card.module.css', { tool_use_id: 'toolu_dup' }), env: { IMPECCABLE_HOOK_HARNESS: 'claude' } },
      { verb: 'hook', stdin: claudeEdit('src/components/Card.module.css', { tool_use_id: 'toolu_dup' }) },
      { verb: 'hook', stdin: claudeEdit('src/components/Card.tsx', { tool_use_id: 'toolu_next' }) },
    ],
  },
  { id: 'hook-harness-vscode-patch-string', verb: 'hook', workspace: 'hook-project', env: { IMPECCABLE_HOOK_HARNESS: 'vscode' }, stdin: { session_id: 'v1', cwd: WS, hook_event_name: 'PostToolUse', tool_name: 'Edit', tool_input: '*** Begin Patch\n*** Update File: src/components/Card.module.css\n@@\n-a\n+b\n*** End Patch\n' } },
  { id: 'hook-harness-forced-github', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.module.css'), env: { IMPECCABLE_HOOK_HARNESS: 'github' }, files: CACHE_FILES },
  { id: 'hook-audit-log', verb: 'hook', workspace: 'hook-project', stdin: claudeEdit('src/components/Card.module.css'), env: { IMPECCABLE_HOOK_LOG: `${WS}/.impeccable/audit.ndjson` }, files: CACHE_FILES },
  {
    id: 'hook-native-platform-skip', verb: 'hook', workspace: 'hook-project',
    setup: (ws) => fs.writeFileSync(`${ws}/PRODUCT.md`, '# P\n\n## Platform\nios\n'),
    stdin: claudeEdit('src/components/Card.module.css'), files: CACHE_FILES,
  },
  // #1644: a native project's web files are still scanned, per edit and at Stop.
  {
    id: 'hook-native-platform-web-file', workspace: 'hook-project', files: CACHE_FILES,
    setup: (ws) => {
      fs.writeFileSync(`${ws}/PRODUCT.md`, '# P\n\n## Platform\nios\n');
      // A build state skips only the build-completion reminder, not the scan.
      fs.mkdirSync(`${ws}/.impeccable/build`, { recursive: true });
      fs.writeFileSync(`${ws}/.impeccable/build/state.json`, '{}\n');
    },
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/page.html') },
      { verb: 'hook', stdin: stop() },
    ],
  },
  {
    id: 'hook-native-platform-ui-package', workspace: 'hook-project', files: CACHE_FILES,
    setup: (ws) => {
      fs.writeFileSync(`${ws}/PRODUCT.md`, '# P\n\n## Platform\nios\n');
      fs.writeFileSync(`${ws}/package.json`, JSON.stringify({ name: 'site', private: true, dependencies: { next: '15.0.0' } }) + '\n');
    },
    // The Stop pass keeps the stylesheet the edit pulled in.
    steps: [
      { verb: 'hook', stdin: claudeEdit('src/components/Card.tsx') },
      { verb: 'hook', stdin: stop() },
    ],
  },
  {
    id: 'hook-config-disabled', verb: 'hook', workspace: 'hook-project',
    setup: (ws) => { fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ hook: { enabled: false } }, null, 2) + '\n'); },
    stdin: claudeEdit('src/components/Card.module.css'), files: CACHE_FILES,
  },
  {
    id: 'hook-config-ignore-rule', verb: 'hook', workspace: 'hook-project',
    setup: (ws) => { fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ detector: { ignoreRules: ['gradient-text'] } }, null, 2) + '\n'); },
    stdin: claudeEdit('src/components/Card.module.css'), files: CACHE_FILES,
  },
  {
    id: 'hook-config-ignore-file', verb: 'hook', workspace: 'hook-project',
    setup: (ws) => { fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ detector: { ignoreFiles: ['src/components/**'] } }, null, 2) + '\n'); },
    stdin: claudeEdit('src/components/Card.module.css'), files: CACHE_FILES,
  },
  // #1087: a linked stylesheet detector.ignoreFiles waives is not reported
  // again under the page that links it.
  ...[['hook-linked-sheet', null], ['hook-linked-sheet-ignored', ['src/vendor/**']]].map(([id, ignoreFiles]) => ({
    id, verb: 'hook', workspace: 'hook-project',
    setup: (ws) => {
      fs.mkdirSync(`${ws}/src/vendor`, { recursive: true });
      fs.writeFileSync(`${ws}/src/vendor/lib.css`, '.unused-text { background-image: linear-gradient(90deg, #f00, #00f); background-clip: text; -webkit-background-clip: text; color: transparent; }\n');
      fs.writeFileSync(`${ws}/src/linked.html`, '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>mock</title>\n<link rel="stylesheet" href="vendor/lib.css"></head><body><main><h1>Mock</h1></main></body></html>\n');
      if (ignoreFiles) {
        fs.mkdirSync(`${ws}/.impeccable`, { recursive: true });
        fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ detector: { ignoreFiles } }, null, 2) + '\n');
      }
    },
    stdin: claudeEdit('src/linked.html'), files: CACHE_FILES,
  })),
  {
    id: 'hook-config-per-edit-all', verb: 'hook', workspace: 'hook-project',
    setup: (ws) => { fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ hook: { perEditRules: 'all' } }, null, 2) + '\n'); },
    stdin: claudeEdit('src/components/Card.tsx'), files: CACHE_FILES,
  },
  {
    id: 'hook-config-max-findings-1', verb: 'hook', workspace: 'hook-project',
    setup: (ws) => { fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ hook: { perEditRules: 'all', limits: { maxFindings: 1, maxChars: 8000 } } }, null, 2) + '\n'); },
    stdin: claudeEdit('src/page.html'), files: CACHE_FILES,
  },
  // Session flows
  {
    id: 'hook-session-fresh-then-pending-then-stop', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    steps: [
      { stdin: claudeEdit('src/components/Card.module.css') },
      { stdin: claudeEdit('src/components/Card.module.css') },
      { stdin: claudeEdit('src/components/Clean.tsx') },
      { stdin: claudeEdit('src/components/Clean.tsx') },
      { stdin: stop() },
      { stdin: stop() },
    ],
  },
  {
    id: 'hook-session-stop-active', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    steps: [{ stdin: claudeEdit('src/components/Card.module.css') }, { stdin: stop({ stop_hook_active: true }) }],
  },
  { id: 'hook-stop-no-touched', verb: 'hook', workspace: 'hook-project', stdin: stop(), files: CACHE_FILES },
  {
    id: 'hook-session-suppression-after-6', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    steps: Array.from({ length: 9 }, () => ({ stdin: claudeEdit('src/components/Card.module.css') })),
  },
  {
    id: 'hook-session-two-sessions', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    steps: [
      { stdin: claudeEdit('src/components/Card.module.css') },
      { stdin: claudeEdit('src/components/Card.module.css', { session_id: 's2' }) },
      { stdin: stop({ session_id: 's2' }) },
    ],
  },
  // Grok Build camelCase envelope (#646): the per-edit pass scans and warms
  // the session cache without remembering findings (Grok drops PostToolUse
  // stdout), the end_turn Stop reports the full set, the observe-only
  // shutdown fire and a stopHookActive re-entry stay silent.
  {
    id: 'hook-session-grok-edit-then-stop', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    steps: [
      { stdin: { sessionId: 'g1', cwd: WS, hookEventName: 'post_tool_use', toolName: 'str_replace', toolInput: { file_path: `${WS}/src/components/Card.module.css` } } },
      { stdin: { sessionId: 'g1', cwd: WS, hookEventName: 'stop', reason: 'end_turn' } },
      { stdin: { sessionId: 'g1', cwd: WS, hookEventName: 'stop', reason: 'shutdown' } },
      { stdin: { sessionId: 'g1', cwd: WS, hookEventName: 'stop', reason: 'end_turn', stopHookActive: true } },
    ],
  },
  // Codex Stop contract (#603): turn_id identifies Codex, whose Stop channel
  // is a top-level decision/block instead of hookSpecificOutput.
  {
    id: 'hook-session-codex-stop-decision', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    steps: [
      { stdin: claudeEdit('src/components/Card.module.css', { session_id: 'cx1', turn_id: 't-1' }) },
      { stdin: stop({ session_id: 'cx1', turn_id: 't-1' }) },
    ],
  },

  // Hermes (#1178): the plugin forces the harness and sends Claude-shaped
  // events; its pre_verify gate reads the same top-level decision/block.
  {
    id: 'hook-session-hermes-stop-decision', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    env: { IMPECCABLE_HOOK_HARNESS: 'hermes' },
    steps: [
      { stdin: claudeEdit('src/components/Card.module.css', { session_id: 'hm1' }) },
      { stdin: stop({ session_id: 'hm1' }) },
    ],
  },

  // Pi: the extension forces the harness too and sends the same events, with
  // the tool call id; it reads the top-level decision/block itself.
  {
    id: 'hook-session-pi-stop-decision', verb: 'hook', workspace: 'hook-project', files: CACHE_FILES,
    env: { IMPECCABLE_HOOK_HARNESS: 'pi' },
    steps: [
      { stdin: claudeEdit('src/components/Card.module.css', { session_id: 'pi1', tool_use_id: 'call-1' }) },
      { stdin: stop({ session_id: 'pi1' }) },
    ],
  },

  // Umbrella session (#1101): the session cwd is a plain folder holding the
  // projects, so the per-edit pass keys each cache to the project root below
  // it. Stop finds them through the per-user session index (in the case's
  // isolated HOME), reports both projects, and writes nothing in the
  // umbrella folder. The second Stop is silent.
  {
    id: 'hook-stop-umbrella-cwd', verb: 'hook', workspace: 'hook-umbrella',
    files: ['.impeccable/**', 'site/.impeccable/**', 'app/.impeccable/**'],
    steps: [
      { stdin: claudeEdit('site/src/a.css', { session_id: 'u1' }) },
      { stdin: claudeEdit('app/src/b.css', { session_id: 'u1' }) },
      { stdin: stop({ session_id: 'u1' }) },
      { stdin: stop({ session_id: 'u1' }) },
    ],
  },

  // --- hook-before-edit.mjs (Cursor) ---
  { id: 'hbe-write-with-findings', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/new.css', content: '.t { background: linear-gradient(90deg,#f00,#00f); -webkit-background-clip: text; color: transparent; }\n' } }, files: CACHE_FILES },
  { id: 'hbe-write-clean', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/new.css', content: '.t { color: #111; }\n' } }, files: CACHE_FILES },
  { id: 'hbe-write-empty-content', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/new.css', content: '' } }, files: CACHE_FILES },
  { id: 'hbe-write-non-ui', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/data.json', content: '{}' } }, files: CACHE_FILES },
  { id: 'hbe-edit-projection', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'StrReplace', tool_input: { path: 'src/components/Card.module.css', old_string: '.card {', new_string: '.card-v2 {' } }, files: CACHE_FILES },
  { id: 'hbe-edit-fragment-only', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Edit', tool_input: { path: 'src/components/Clean.tsx', new_string: 'x' } }, files: CACHE_FILES },
  { id: 'hbe-edit-old-missing', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Edit', tool_input: { path: 'src/components/Clean.tsx', old_string: 'NOPE', new_string: 'x' } }, files: CACHE_FILES },
  { id: 'hbe-shell-heredoc', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Shell', tool_input: { command: 'cat > src/x.css <<\'EOF\'\n.t { background: linear-gradient(90deg,#f00,#00f); -webkit-background-clip: text; color: transparent; }\nEOF\n' } }, files: CACHE_FILES },
  { id: 'hbe-shell-redirect-no-content', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Shell', tool_input: { command: 'echo hi > src/x.css' } }, files: CACHE_FILES },
  { id: 'hbe-shell-cp', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Shell', tool_input: { command: 'cp src/components/Card.module.css src/copy.css' } }, files: CACHE_FILES },
  { id: 'hbe-html-engine', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/new.html', content: '<!doctype html><html><head><style>.k{color:#777;background:#666}</style></head><body><p class="k">low contrast</p></body></html>' } }, files: CACHE_FILES },
  { id: 'hbe-no-file', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Shell', tool_input: { command: 'ls' } }, files: CACHE_FILES },
  { id: 'hbe-stdin-empty', verb: 'hook-before-edit', workspace: 'hook-project', stdin: '', files: CACHE_FILES },
  { id: 'hbe-stdin-malformed', verb: 'hook-before-edit', workspace: 'hook-project', stdin: '{', files: CACHE_FILES },
  { id: 'hbe-env-disabled', verb: 'hook-before-edit', workspace: 'hook-project', stdin: '{', env: { IMPECCABLE_HOOK_DISABLED: 'true' }, files: CACHE_FILES },
  { id: 'hbe-outside-project', verb: 'hook-before-edit', workspace: 'hook-project', stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: '<REPO>/tests/x.css', content: '.a{}' } }, files: CACHE_FILES },
  {
    id: 'hbe-denial-downgrade-after-6', verb: 'hook-before-edit', workspace: 'hook-project', files: CACHE_FILES,
    steps: Array.from({ length: 8 }, () => ({ stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/new.css', content: '.t { background: linear-gradient(90deg,#f00,#00f); -webkit-background-clip: text; color: transparent; }\n' } } })),
  },
  {
    id: 'hbe-native-platform', verb: 'hook-before-edit', workspace: 'hook-project',
    setup: (ws) => fs.writeFileSync(`${ws}/PRODUCT.md`, '# P\n\n## Platform\nandroid\n'),
    stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/new.css', content: '.t { background: linear-gradient(90deg,#f00,#00f); -webkit-background-clip: text; color: transparent; }\n' } }, files: CACHE_FILES,
  },

  {
    id: 'hbe-native-platform-web-file', verb: 'hook-before-edit', workspace: 'hook-project',
    setup: (ws) => fs.writeFileSync(`${ws}/PRODUCT.md`, '# P\n\n## Platform\nandroid\n'),
    stdin: { hook_event_name: 'preToolUse', conversation_id: 'cv1', workspace_roots: [WS], tool_name: 'Write', tool_input: { path: 'src/new.html', content: '<!doctype html><style>.t { background: linear-gradient(90deg,#f00,#00f); -webkit-background-clip: text; color: transparent; }</style><h1 class="t">Hi</h1>\n' } }, files: CACHE_FILES,
  },

  // --- hook-admin.mjs ---
  { id: 'hadmin-status-default', verb: 'hook-admin', workspace: 'hook-project', args: ['status'], files: CACHE_FILES },
  { id: 'hadmin-status-noargs', verb: 'hook-admin', workspace: 'hook-project', args: [], files: CACHE_FILES },
  { id: 'hadmin-unknown-action', verb: 'hook-admin', workspace: 'hook-project', args: ['bogus'], files: CACHE_FILES },
  { id: 'hadmin-off', verb: 'hook-admin', workspace: 'hook-project', args: ['off'], files: CACHE_FILES },
  {
    id: 'hadmin-user-account-install', verb: 'hook-admin', workspace: 'hook-project', platforms: ['linux', 'darwin'],
    env: { CLAUDE_CONFIG_DIR: '<WS>/claude-account' },
    files: [...CACHE_FILES, 'claude-account/installed-settings.json'],
    setup(ws) {
      for (const provider of ['.claude', '.cursor']) {
        fs.rmSync(`${ws}/${provider}/skills/impeccable`, { recursive: true, force: true });
      }
      fs.mkdirSync(`${ws}/claude-account/skills/impeccable/scripts`, { recursive: true });
      fs.writeFileSync(`${ws}/claude-account/skills/impeccable/scripts/impeccable`, '#!/bin/sh\n');
    },
    steps: [
      { args: ['on'] },
      { args: ['status'] },
      { args: ['on'], setup(ws) {
        fs.copyFileSync(`${ws}/claude-account/settings.json`, `${ws}/claude-account/installed-settings.json`);
        fs.rmSync(`${ws}/claude-account/skills/impeccable`, { recursive: true, force: true });
        fs.rmSync(`${ws}/claude-account/settings.json`);
      } },
    ],
  },
  { id: 'hadmin-on', verb: 'hook-admin', workspace: 'hook-project', args: ['on'], files: CACHE_FILES },
  { id: 'hadmin-on-twice', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES, steps: [{ args: ['on'] }, { args: ['on'] }, { args: ['status'] }] },
  { id: 'hadmin-off-then-status', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES, steps: [{ args: ['off'] }, { args: ['status'] }, { args: ['on'] }, { args: ['status'] }] },
  { id: 'hadmin-ignore-rule', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-rule', 'Side-Tab', '--reason', 'because', 'reasons'], files: CACHE_FILES },
  { id: 'hadmin-ignore-rule-missing', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-rule'], files: CACHE_FILES },
  { id: 'hadmin-ignore-rule-overused-font', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-rule', 'overused-font'], files: CACHE_FILES },
  { id: 'hadmin-ignore-rule-overused-font-all', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-rule', 'overused-font', '--all-values'], files: CACHE_FILES },
  { id: 'hadmin-ignore-rule-unknown-flag', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-rule', 'side-tab', '--nope'], files: CACHE_FILES },
  { id: 'hadmin-ignore-file', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-file', 'src/legacy/**'], files: CACHE_FILES },
  { id: 'hadmin-ignore-file-local', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-file', 'src/legacy/**', '--local'], files: CACHE_FILES },
  { id: 'hadmin-ignore-file-both-scopes', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-file', 'a/**', '--local', '--shared'], files: CACHE_FILES },
  { id: 'hadmin-ignore-file-reason', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-file', 'a/**', '--reason', 'x'], files: CACHE_FILES },
  { id: 'hadmin-ignore-file-two-globs', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-file', 'a/**', 'b/**'], files: CACHE_FILES },
  { id: 'hadmin-ignore-file-none', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-file'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', 'Inter'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-multiword', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', 'Space', 'Grotesk', '--reason', 'user confirmed:', 'brand'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-scoped', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'design-system-font-size', '*', '--file', 'src/z.js', '--files=src/a.js', '--file', 'src/a.js'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-wildcard-unscoped', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'design-system-font-size', '*'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-wildcard-unscoped-font', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', '*'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-file-missing-glob', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', 'Inter', '--file'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-file-empty', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', 'Inter', '--file='], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-file-flag-as-glob', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', 'Inter', '--file', '--local'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-local', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', 'Inter', '--local'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-missing', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-unknown-flag', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'overused-font', 'Inter', '--wat'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-twice-updates-reason', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES, steps: [{ args: ['ignore-value', 'overused-font', 'Inter'] }, { args: ['ignore-value', 'overused-font', 'inter', '--reason=second'] }, { args: ['status'] }] },
  // upstream be87f5eb (#662): exact values for rules that cannot extract one are inert and refused
  { id: 'hadmin-ignore-value-inert-exact', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'cramped-padding', 'padding: 4px 8px'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-inert-scoped', verb: 'hook-admin', workspace: 'hook-project', args: ['ignore-value', 'side-tab', 'Inter', '--file', 'a.css'], files: CACHE_FILES },
  { id: 'hadmin-ignore-value-inert-then-wildcard', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES, steps: [{ args: ['ignore-value', 'cramped-padding', 'padding: 4px 8px'] }, { args: ['ignore-value', 'cramped-padding', '*', '--file', 'index.html'] }, { args: ['status'] }] },
  { id: 'hadmin-reset-empty', verb: 'hook-admin', workspace: 'hook-project', args: ['reset'], files: CACHE_FILES },
  { id: 'hadmin-full-cycle', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES, steps: [{ args: ['ignore-rule', 'side-tab'] }, { args: ['ignore-file', 'x/**', '--local'] }, { args: ['ignore-value', 'overused-font', 'Inter'] }, { args: ['status'] }, { args: ['reset'] }, { args: ['status'] }] },
  {
    id: 'hadmin-legacy-migration', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES,
    setup: (ws) => { fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.writeFileSync(`${ws}/.impeccable/config.json`, JSON.stringify({ hook: { enabled: true, quiet: true, ignoreRules: ['legacy-rule'], advisoryRules: 'include', consent: 'accepted' }, other: { keep: 1 } }, null, 2) + '\n'); },
    steps: [{ args: ['status'] }, { args: ['ignore-rule', 'side-tab'] }, { args: ['status'] }],
  },
  {
    id: 'hadmin-malformed-config', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES,
    setup: (ws) => { fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.writeFileSync(`${ws}/.impeccable/config.json`, '{ nope'); },
    steps: [{ args: ['status'] }, { args: ['off'] }],
  },
  {
    id: 'hadmin-on-repairs-existing-manifest', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES,
    setup: (ws) => { fs.mkdirSync(`${ws}/.claude`, { recursive: true }); fs.writeFileSync(`${ws}/.claude/settings.local.json`, JSON.stringify({ permissions: { allow: ['Bash(ls)'] }, hooks: { PostToolUse: [{ matcher: 'Edit', hooks: [{ type: 'command', command: 'node old/skills/impeccable/scripts/hook.mjs' }] }, { matcher: 'Write', hooks: [{ type: 'command', command: 'echo other' }] }] } }, null, 2) + '\n'); },
    args: ['on'],
  },
  // The retired Cursor before-edit gate moves to postToolUse; the foreign
  // preToolUse entry and the other event stay.
  {
    id: 'hadmin-on-migrates-cursor-gate', verb: 'hook-admin', workspace: 'hook-project', files: CACHE_FILES,
    setup: (ws) => { fs.mkdirSync(`${ws}/.cursor`, { recursive: true }); fs.writeFileSync(`${ws}/.cursor/hooks.json`, JSON.stringify({ version: 1, hooks: { preToolUse: [{ command: './audit.sh', matcher: 'Shell' }, { command: '[ ! -f ".cursor/skills/impeccable/scripts/impeccable" ] || ".cursor/skills/impeccable/scripts/impeccable" hook-before-edit', timeout: 5 }], stop: [{ command: './notify.sh' }] } }, null, 2) + '\n'); },
    args: ['on'],
  },
  {
    id: 'hadmin-on-malformed-manifest-backup', verb: 'hook-admin', workspace: 'hook-project', files: [...CACHE_FILES, '.cursor/hooks.json.bak'],
    setup: (ws) => { fs.mkdirSync(`${ws}/.cursor`, { recursive: true }); fs.writeFileSync(`${ws}/.cursor/hooks.json`, '{ broken'); },
    args: ['on'],
  },
];
