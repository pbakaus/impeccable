/**
 * `impeccable detect` corpus.
 *
 * Every antipattern fixture is scanned individually in JSON and text mode with
 * --no-config (the repo's own .impeccable config ignores tests/fixtures), plus
 * directory scans, project-config / DESIGN.md / inline-ignore behaviour from
 * the detect-config workspace, and the flag surface (help, scope, quiet,
 * no-advisory, errors).
 */
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { REPO_ROOT } from '../lib.mjs';

const FIXTURES = path.join(REPO_ROOT, 'tests', 'fixtures', 'antipatterns');
const WIRING = path.join(REPO_ROOT, 'tests', 'fixtures', 'wiring', 'before.html');
const WIRING_AFTER = path.join(REPO_ROOT, 'tests', 'fixtures', 'wiring', 'after.html');

/** A one-page project for detect --before / --kept (package.json marks its root). */
function stageWiringPage(ws) {
  fs.writeFileSync(path.join(ws, 'package.json'), '{"name":"wiring"}\n');
  fs.copyFileSync(WIRING, path.join(ws, 'page.html'));
}

const DETECT_FIX_PAGE = `<!doctype html>
<html>
<head>
<style>
body { background: #0f172a; color: #f8fafc; }
.grid-bg {
  position: absolute;
  inset: 0;
  pointer-events: none;
  background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px);
  background-size: 36px 36px;
}
.card {
  background: #1e293b;
  border: 1px solid #334155;
  box-shadow: 0 0 24px rgba(99, 102, 241, 0.55);
}
.hero-title {
  background-image: linear-gradient(90deg, #94a3b8, #f8fafc);
  background-clip: text;
  color: transparent;
}
</style>
</head>
<body>
<header><div class="grid-bg"></div><h1 class="hero-title">Hero</h1></header>
<div class="card"><p>Metrics</p></div>
</body>
</html>
`;

function stageDetectFixPage(ws) {
  fs.writeFileSync(path.join(ws, 'page.html'), DETECT_FIX_PAGE);
}

function stageDetectFixIgnoresProject(ws) {
  fs.mkdirSync(path.join(ws, '.impeccable'), { recursive: true });
  fs.mkdirSync(path.join(ws, 'vendor'), { recursive: true });
  fs.writeFileSync(
    path.join(ws, '.impeccable', 'config.json'),
    JSON.stringify({
      detector: {
        ignoreFiles: ['vendor/**'],
        ignoreRules: ['codex-grid-background'],
      },
    }) + '\n',
  );
  const html = `<!doctype html>
<html>
<head>
<style>
.grid-bg { position: absolute; inset: 0; background-image: linear-gradient(rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(90deg, rgba(255,255,255,0.08) 1px, transparent 1px); background-size: 36px 36px; }
.tight-keep { font-size: 48px; letter-spacing: -0.09em; }
.tight-fix { font-size: 48px; letter-spacing: -0.09em; }
</style>
</head>
<body>
<div class="grid-bg"></div>
<!-- impeccable-disable-next-line extreme-negative-tracking -->
<h1 class="tight-keep">Waived tight display headline</h1>
<h2 class="tight-fix">Reported tight display headline</h2>
</body>
</html>
`;
  fs.writeFileSync(path.join(ws, 'index.html'), html);
  fs.writeFileSync(path.join(ws, 'vendor', 'ignored.html'), html);
}

/**
 * A project whose DESIGN.md declares `primary` and whose pages wear purple:
 * a static HTML page with a purple heading and a violet gradient, and a
 * component with Tailwind purple classes.
 */
function stageBrandProject(ws, primary) {
  fs.writeFileSync(path.join(ws, 'package.json'), '{"name":"brand"}\n');
  fs.writeFileSync(
    path.join(ws, 'DESIGN.md'),
    `---\ncolors:\n  primary: "${primary}"\n  surface: "#ffffff"\n---\n# Brand\n\nThe primary colour is the brand.\n`,
  );
  fs.mkdirSync(path.join(ws, 'src'), { recursive: true });
  fs.writeFileSync(
    path.join(ws, 'src', 'page.html'),
    '<!doctype html>\n<html lang="en">\n<head>\n<style>\n'
      + 'h1 { color: #5c2d91; font-size: 32px; }\n'
      + '.promo { color: #7c3aed; }\n'
      + '</style>\n</head>\n<body>\n<h1>Featured services</h1>\n'
      + '<p class="promo">The brand purple on a promotion.</p>\n</body>\n</html>\n',
  );
  fs.writeFileSync(
    path.join(ws, 'src', 'Hero.jsx'),
    'export const Hero = () => (\n'
      + '  <section className="bg-gradient-to-r from-violet-600 to-indigo-600">\n'
      + '    <h1 className="text-purple-700 text-5xl">Featured services</h1>\n'
      + '  </section>\n);\n',
  );
}

// A git repo with one commit, then a change of every kind on top of it, for
// `detect --changed`. Git runs isolated from the user's config.
const GIT_ENV = {
  GIT_AUTHOR_NAME: 'Oracle', GIT_AUTHOR_EMAIL: 'oracle@example.com', GIT_AUTHOR_DATE: '2026-01-02T03:04:05Z',
  GIT_COMMITTER_NAME: 'Oracle', GIT_COMMITTER_EMAIL: 'oracle@example.com', GIT_COMMITTER_DATE: '2026-01-02T03:04:05Z',
  GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null',
};
const git = (ws, ...args) => execFileSync('git', ['-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', '-c', 'core.fsmonitor=false', '-c', 'init.defaultBranch=main', ...args], { cwd: ws, env: { ...process.env, ...GIT_ENV }, stdio: 'ignore' });
const FLAGGED_CSS = '.a { font-family: Inter, sans-serif; }\n';
function stageChangedRepo(ws, { dirty = true, branch = false } = {}) {
  const put = (rel, text) => {
    fs.mkdirSync(path.dirname(path.join(ws, rel)), { recursive: true });
    fs.writeFileSync(path.join(ws, rel), text);
  };
  put('.gitignore', '.oracle-home/\nignored/\n');
  put('src/clean.css', FLAGGED_CSS);
  put('src/modified.css', '.m { color: red; }\n');
  put('src/deleted.css', FLAGGED_CSS);
  git(ws, 'init', '-q');
  git(ws, 'add', '.');
  git(ws, 'commit', '-qm', 'init');
  // A committed UI file on a feature branch. A clean work tree makes bare
  // `--changed` scan nothing; `--changed=main` still sees this file.
  if (branch) {
    git(ws, 'checkout', '-q', '-b', 'feature');
    put('src/branch.css', FLAGGED_CSS);
    git(ws, 'add', 'src/branch.css');
    git(ws, 'commit', '-qm', 'branch');
  }
  if (!dirty) return;
  put('src/modified.css', FLAGGED_CSS);
  fs.rmSync(path.join(ws, 'src/deleted.css'));
  put('src/New.jsx', 'export const New = () => <p style={{ fontFamily: "Inter" }}>new</p>;\n');
  put('src/notes.md', 'font-family: Inter\n');
  put('ignored/skip.css', FLAGGED_CSS);
}

export default function cases() {
  const out = [];
  const entries = fs.readdirSync(FIXTURES, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name));

  for (const ent of entries) {
    const rel = `tests/fixtures/antipatterns/${ent.name}`;
    const id = ent.name.replace(/[^a-z0-9]+/gi, '-').toLowerCase();
    out.push({
      id: `detect-fixture-json-${id}`,
      verb: 'detect',
      args: ['--no-config', '--json', `<REPO>/${rel}`],
      isolateHome: false,
    });
    out.push({
      id: `detect-fixture-text-${id}`,
      verb: 'detect',
      args: ['--no-config', `<REPO>/${rel}`],
      isolateHome: false,
    });
  }

  out.push(
    ...[false, true].map(noAdvisory => ({
      id: `detect-hard-offset-shadow-lists-${noAdvisory ? 'no-advisory' : 'advisory'}`,
      verb: 'detect',
      args: ['--no-config', '--json', ...(noAdvisory ? ['--no-advisory'] : []), 'lists.html'],
      setup: ws => fs.copyFileSync(path.join(REPO_ROOT, 'tests/fixtures/hard-offset-shadow/lists.html'), path.join(ws, 'lists.html')),
    })),
    ...[false, true].map(noAdvisory => ({
      id: `detect-hard-offset-shadow-colors-${noAdvisory ? 'no-advisory' : 'advisory'}`,
      verb: 'detect',
      args: ['--no-config', '--json', ...(noAdvisory ? ['--no-advisory'] : []), 'colors.html'],
      setup: ws => fs.copyFileSync(path.join(REPO_ROOT, 'tests/fixtures/hard-offset-shadow/colors.html'), path.join(ws, 'colors.html')),
    })),
    ...[false, true].map(noAdvisory => ({
      id: `detect-hard-offset-shadow-${noAdvisory ? 'no-advisory' : 'advisory'}`,
      verb: 'detect',
      args: ['--no-config', '--json', ...(noAdvisory ? ['--no-advisory'] : []), 'shadow.html'],
      setup: ws => fs.writeFileSync(path.join(ws, 'shadow.html'), '<div style="width:220px;height:96px;color:#222;background:#fff;box-shadow:4px 4px 0 #333"></div>'),
    })),
    // hover-layout-shift forces :hover and :focus in a browser, so
    // only a URL scan runs it (crates/browser/tests/hover_layout_shift.rs).
    // The static engine reads the same fixture and must stay quiet on it.
    {
      id: 'detect-hover-layout-shift-static',
      verb: 'detect',
      args: ['--no-config', '--json', 'states.html'],
      setup: ws => fs.copyFileSync(path.join(REPO_ROOT, 'tests/fixtures/hover-layout-shift/states.html'), path.join(ws, 'states.html')),
    },
    { id: 'detect-dir-json-all-fixtures', verb: 'detect', args: ['--no-config', '--json', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-dir-text-all-fixtures', verb: 'detect', args: ['--no-config', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-dir-quiet-all-fixtures', verb: 'detect', args: ['--no-config', '--quiet', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-scope-type', verb: 'detect', args: ['--no-config', '--json', '--scope', 'type', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-scope-layout-text', verb: 'detect', args: ['--no-config', '--scope', 'layout', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-scope-both', verb: 'detect', args: ['--no-config', '--json', '--scope', 'type,layout', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-scope-unknown', verb: 'detect', args: ['--no-config', '--json', '--scope', 'nope', `<REPO>/tests/fixtures/antipatterns/blinking-cursor.html`], isolateHome: false },
    { id: 'detect-no-advisory-json', verb: 'detect', args: ['--no-config', '--no-advisory', '--json', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-no-advisory-text', verb: 'detect', args: ['--no-config', '--no-advisory', `<REPO>/tests/fixtures/antipatterns`], isolateHome: false, timeoutMs: 180_000 },
    { id: 'detect-multifile-json', verb: 'detect', args: ['--no-config', '--json', `<REPO>/tests/fixtures/antipatterns/multifile`], isolateHome: false },
    { id: 'detect-multifile-text', verb: 'detect', args: ['--no-config', `<REPO>/tests/fixtures/antipatterns/multifile`], isolateHome: false },
    { id: 'detect-framework-vite-json', verb: 'detect', args: ['--no-config', '--json', `<REPO>/tests/fixtures/antipatterns/framework-vite`], isolateHome: false },
    { id: 'detect-framework-next-tailwind-json', verb: 'detect', args: ['--no-config', '--json', `<REPO>/tests/fixtures/antipatterns/framework-next-tailwind`], isolateHome: false },
    { id: 'detect-framework-next-modules-text', verb: 'detect', args: ['--no-config', `<REPO>/tests/fixtures/antipatterns/framework-next-modules`], isolateHome: false },
    { id: 'detect-framework-next-cssinjs-json', verb: 'detect', args: ['--no-config', '--json', `<REPO>/tests/fixtures/antipatterns/framework-next-cssinjs`], isolateHome: false },
    {
      id: 'detect-jsx-commented-img', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'repro.tsx'), `function Row({ label, value }: { label: string; value: string }) {
  return (
    <>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </>
  );
}

function Thumb({ url }: { url?: string }) {
  return (
    <div>
      {url ? (
        // Plain <img>: presigned thumbnail URL
        <img src={url} alt="" />
      ) : null}
    </div>
  );
}
`),
      args: ['--no-config', '--json', 'repro.tsx'],
    },
    // #884: a non-HTML file only gets the regex engine. Text mode says so, even
    // on a zero-finding run.
    {
      id: 'detect-regex-only-note', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'probe.astro'), '<p style="font-size:8px">tiny functional label</p>\n'),
      args: ['--no-config', 'probe.astro'],
    },
    {
      id: 'detect-unresolved-custom-property-padding', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'image-card.html'), `<!doctype html>
<link rel="stylesheet" href="brand/tokens.css">
<style>
  .reverse {
    background: #f5f5f5;
    padding: var(--brand-pad-y) var(--brand-pad-x);
  }
</style>
<div class="reverse"><p>Readable card copy</p></div>
`),
      args: ['--no-config', '--json', 'image-card.html'],
    },
    // REN-2849: diagonal ambient drift (vertical travel >= half horizontal) is
    // not a horizontal marquee, while a true horizontal loop still fires.
    {
      id: 'detect-marquee-diagonal-drift', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'city-painting.html'), `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<style>
  body { margin: 0; padding: 24px; background: #fff; color: #1a1a1a; font: 16px/1.5 system-ui, sans-serif; }
  .cp__flock { animation: cp-fly 28s linear infinite; }
  .ticker { animation: ticker-scroll 18s linear infinite; }
  @keyframes cp-fly { from { transform: translate(28%, 72%); } to { transform: translate(108%, -8%); } }
  @keyframes ticker-scroll { from { transform: translate(0%, -50%); } to { transform: translate(-50%, -50%); } }
</style>
</head>
<body>
  <div class="cp__flock"><i></i></div>
  <div class="ticker"><span>Breaking news</span></div>
</body>
</html>
`),
      args: ['--no-config', '--json', 'city-painting.html'],
    },
    // REN-2880: hatched progress/meter fills, chart bars, legend swatches, and
    // key-repeated SVG patterns are exempt from repeating-stripes-gradient,
    // while decorative surface stripes still fire.
    {
      id: 'detect-repeating-stripes-data-marks', verb: 'detect',
      setup: (ws) => {
        fs.writeFileSync(path.join(ws, 'exempt-only.html'), `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<style>
  :root { --frame: #edcb5f; }
  .fill {
    background: var(--frame) repeating-linear-gradient(135deg, transparent 0 5px, rgba(125,95,12,.55) 5px 6px);
  }
  .legend-swatch {
    background: #ecfccb repeating-linear-gradient(135deg, transparent 0 4px, rgba(77,124,15,.45) 4px 5px);
  }
  .series-bar {
    background: #ecfccb repeating-linear-gradient(135deg, transparent 0 4px, rgba(77,124,15,.45) 4px 5px);
  }
  .key-chip {
    padding: 8px 12px;
    background: var(--frame) repeating-linear-gradient(135deg, transparent 0 5px, rgba(125,95,12,.55) 5px 6px);
  }
</style>
</head>
<body>
  <svg width="40" height="24"><defs><pattern id="framing" width="10" height="10"><rect width="10" height="10" fill="#edcb5f"/><path d="M0 10L10 0" stroke="#7d5f0c"/></pattern></defs><rect fill="url(#framing)" width="34" height="22"/></svg>
  <div role="progressbar" aria-valuenow="60"><div class="fill" style="width:60%"></div></div>
  <div class="legend"><span class="legend-swatch"></span></div>
  <div class="series-bar"></div>
  <div class="key-chip">Framed</div>
</body>
</html>
`);
        fs.writeFileSync(path.join(ws, 'decorative.html'), `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<style>
  .hero-stripes {
    padding: 16px;
    background: #eef2ff repeating-linear-gradient(-45deg, rgba(59,130,246,.14) 0 6px, transparent 6px 12px);
  }
</style>
</head>
<body>
  <section class="hero-stripes"><h1>Launch</h1></section>
</body>
</html>
`);
      },
      args: ['--no-config', '--json', '.'],
    },

    // Flag surface and errors
    { id: 'detect-help', verb: 'detect', args: ['--help'] },
    { id: 'detect-github-json', verb: 'detect', args: ['--github', '--json'] },
    { id: 'detect-github-list-rules', verb: 'detect', args: ['--list-rules', '--github'] },
    {
      id: 'detect-github', verb: 'detect',
      setup: (ws) => fs.writeFileSync(
        path.join(ws, 'card.html'),
        '<div style="border-left: 4px solid #ff0000; border-radius: 10px">x</div>\n',
      ),
      args: ['--no-config', '--github', 'card.html'],
    },
    {
      id: 'detect-github-clean', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'ok.css'), 'body { margin: 0; }\n'),
      args: ['--no-config', '--github', 'ok.css'],
    },
    {
      // One live file-level waiver, one stale file-level waiver, a partial
      // multi-rule line waiver, a stale next-line, a live next-line, and a
      // file-level `*` on a clean component. Staged into the workspace so the
      // repo's own `.impeccable/config.json` (`crates/*/tests/fixtures/**` in
      // ignoreFiles) does not skip them once nearest-project config applies.
      id: 'detect-unused-ignores', verb: 'detect',
      setup: (ws) => {
        const src = path.join(REPO_ROOT, 'crates', 'detect', 'tests', 'fixtures', 'unused-ignores');
        for (const f of ['page.html', 'brand.css', 'Quiet.tsx']) {
          fs.copyFileSync(path.join(src, f), path.join(ws, f));
        }
      },
      args: [
        '--no-design-system', '--json', '--report-unused-ignores',
        'page.html',
        'brand.css',
        'Quiet.tsx',
      ],
    },
    // --changed: the UI files git reports as changed.
    { id: 'detect-changed-json', verb: 'detect', setup: (ws) => stageChangedRepo(ws), args: ['--no-config', '--json', '--changed'] },
    { id: 'detect-changed-text', verb: 'detect', setup: (ws) => stageChangedRepo(ws), args: ['--no-config', '--changed'] },
    { id: 'detect-changed-clean', verb: 'detect', setup: (ws) => stageChangedRepo(ws, { dirty: false }), args: ['--no-config', '--changed'] },
    { id: 'detect-changed-clean-json', verb: 'detect', setup: (ws) => stageChangedRepo(ws, { dirty: false }), args: ['--no-config', '--json', '--changed'] },
    { id: 'detect-changed-not-a-repo', verb: 'detect', args: ['--json', '--changed'] },
    // Even a valid ref is a positional target after bare --changed.
    { id: 'detect-changed-with-target', verb: 'detect', setup: (ws) => stageChangedRepo(ws), args: ['--changed', 'main'] },
    { id: 'detect-changed-base-json', verb: 'detect', setup: (ws) => stageChangedRepo(ws, { dirty: false, branch: true }), args: ['--no-config', '--json', '--changed=main'] },
    { id: 'detect-changed-base-bad-ref', verb: 'detect', setup: (ws) => stageChangedRepo(ws, { dirty: false }), args: ['--no-config', '--json', '--changed=no-such-ref'] },
    { id: 'detect-sarif-json', verb: 'detect', args: ['--sarif', '--json'] },
    { id: 'detect-gitlab-json', verb: 'detect', args: ['--gitlab', '--json'] },
    {
      id: 'detect-sarif', verb: 'detect',
      setup: (ws) => fs.writeFileSync(
        path.join(ws, 'card.html'),
        '<div style="border-left: 4px solid #ff0000; border-radius: 10px">x</div>\n',
      ),
      args: ['--no-config', '--sarif', 'card.html'],
      // driver.version is the crate version. The lookahead keeps the SARIF
      // log version (2.1.0, which is followed by "runs") pinned.
      normalize: [[
        '"version": "\\d+\\.\\d+\\.\\d+"(?=,\\s+"informationUri")',
        '',
        '"version": "<ENGINE>"',
      ]],
    },
    {
      id: 'detect-sarif-clean', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'ok.css'), 'body { margin: 0; }\n'),
      args: ['--no-config', '--sarif', 'ok.css'],
      normalize: [[
        '"version": "\\d+\\.\\d+\\.\\d+"(?=,\\s+"informationUri")',
        '',
        '"version": "<ENGINE>"',
      ]],
    },
    {
      id: 'detect-gitlab', verb: 'detect',
      setup: (ws) => fs.writeFileSync(
        path.join(ws, 'card.html'),
        '<div style="border-left: 4px solid #ff0000; border-radius: 10px">x</div>\n',
      ),
      args: ['--no-config', '--gitlab', 'card.html'],
    },
    {
      id: 'detect-gitlab-clean', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'ok.css'), 'body { margin: 0; }\n'),
      args: ['--no-config', '--gitlab', 'ok.css'],
    },
    { id: 'detect-list-rules', verb: 'detect', args: ['--list-rules'] },
    { id: 'detect-list-rules-json', verb: 'detect', args: ['--list-rules', '--json'] },
    { id: 'detect-list-rules-quiet', verb: 'detect', args: ['--list-rules', '--quiet'] },
    { id: 'detect-list-rules-with-target', verb: 'detect', args: ['--list-rules', 'src/'] },
    { id: 'detect-list-rules-with-cdp', verb: 'detect', args: ['--list-rules', '--cdp', '9222'] },
    { id: 'detect-no-args', verb: 'detect', args: [] },
    { id: 'detect-missing-file', verb: 'detect', args: ['--no-config', 'does-not-exist.html'] },
    { id: 'detect-missing-file-json', verb: 'detect', args: ['--no-config', '--json', 'does-not-exist.html'] },
    // #711: a target that cannot be scanned forces exit 1, and that takes
    // precedence over findings from the targets that did scan.
    {
      id: 'detect-missing-file-with-findings', verb: 'detect',
      args: ['--no-config', '--json', `<REPO>/tests/fixtures/antipatterns/layout.html`, 'does-not-exist.html'],
      isolateHome: false,
    },
    // #1713: a clean target next to one that cannot be scanned prints no
    // `[]`, so the failed run cannot read as a clean one.
    {
      id: 'detect-missing-file-with-clean-json', verb: 'detect',
      setup: (ws) => fs.writeFileSync(path.join(ws, 'clean.html'), '<!doctype html><title>t</title><p>Hi</p>\n'),
      args: ['--no-config', '--json', 'clean.html', 'does-not-exist.html'],
    },
    {
      id: 'detect-unreadable-file-json', verb: 'detect',
      setup: (ws) => {
        const p = path.join(ws, 'locked.html');
        fs.writeFileSync(p, '<div style="border-left: 4px solid #ff0000">x</div>\n');
        fs.chmodSync(p, 0o000);
      },
      args: ['--no-config', '--json', 'locked.html'],
    },
    {
      // The readable file carries a rounded card so it produces a finding:
      // the point of the case is that a scanned target still reports next to
      // the unreadable one's error.
      id: 'detect-unreadable-file-in-dir', verb: 'detect',
      setup: (ws) => {
        const card = '<div style="border-left: 4px solid #ff0000; border-radius: 10px">x</div>\n';
        fs.writeFileSync(path.join(ws, 'a.html'), card);
        const p = path.join(ws, 'b.html');
        fs.writeFileSync(p, card);
        fs.chmodSync(p, 0o000);
      },
      args: ['--no-config', '--json', '.'],
    },
    { id: 'detect-unknown-flag', verb: 'detect', args: ['--bogus', `<REPO>/tests/fixtures/antipatterns/blinking-cursor.html`], isolateHome: false },
    { id: 'detect-bad-viewport', verb: 'detect', args: ['--viewport', 'wide', `<REPO>/tests/fixtures/antipatterns/blinking-cursor.html`], isolateHome: false },
    // --cdp / --target (#951): the flag surface only. Attaching needs a
    // running browser, which the oracle cannot host; crates/browser/tests/
    // cdp_attach.rs covers the scan.
    { id: 'detect-cdp-missing-value', verb: 'detect', args: ['--cdp', '--json'] },
    { id: 'detect-cdp-remote-host', verb: 'detect', args: ['--cdp', '10.0.0.5:9222', '--json'] },
    { id: 'detect-cdp-bad-port', verb: 'detect', args: ['--cdp=70000'] },
    { id: 'detect-cdp-bad-path', verb: 'detect', args: ['--cdp', 'ws://127.0.0.1:9222/json/list'] },
    { id: 'detect-cdp-with-targets', verb: 'detect', args: ['--cdp', '9222', `<REPO>/tests/fixtures/antipatterns/blinking-cursor.html`], isolateHome: false },
    { id: 'detect-cdp-with-viewport', verb: 'detect', args: ['--cdp', '9222', '--viewport', '390x844'] },
    { id: 'detect-target-without-cdp', verb: 'detect', args: ['--target', 'app', `<REPO>/tests/fixtures/antipatterns/blinking-cursor.html`], isolateHome: false },
    { id: 'detect-target-missing-value', verb: 'detect', args: ['--cdp', '9222', '--target'] },
    // --element: the flag surface only. Measuring a rendered element needs
    // Chromium, which the oracle cannot host; crates/browser/tests/element_measure.rs
    // covers the full browser pass.
    { id: 'detect-element-missing-value', verb: 'detect', args: ['--element', '--json'] },
    { id: 'detect-element-no-target', verb: 'detect', args: ['--element', '.cta'] },
    { id: 'detect-element-conflict', verb: 'detect', args: ['--element', '.cta', '--changed', 'http://localhost:5173'] },
    { id: 'detect-element-fix-conflict', verb: 'detect', args: ['--fix', '--element', '.cta', '.'] },
    // Sign-in closed (no cached answer in a fresh home): --help leaves out the Pro rows.
    { id: 'cli-help', verb: 'cli-help', args: [], env: { IMPECCABLE_HOME: '<WS>/impeccable-home' } },
    {
      id: 'cli-version', verb: 'cli-version', args: [],
      // A fixture skill dir keeps the golden off every release cadence.
      setup: (ws) => fs.writeFileSync(path.join(ws, 'SKILL.md'), '---\nname: impeccable\nversion: 9.9.9\n---\n'),
      env: { IMPECCABLE_SKILL_DIR: '<WS>' },
      normalize: [['\\(engine [^)]+\\)', 'g', '(engine <ENGINE>)']],
    },

    // Project config, DESIGN.md, inline ignores (detect-config workspace)
    { id: 'detect-config-page-json', verb: 'detect', workspace: 'detect-config', args: ['--json', 'src/page.html'] },
    { id: 'detect-config-page-text', verb: 'detect', workspace: 'detect-config', args: ['src/page.html'] },
    { id: 'detect-config-page-no-config', verb: 'detect', workspace: 'detect-config', args: ['--no-config', '--json', 'src/page.html'] },
    { id: 'detect-config-page-no-design-system', verb: 'detect', workspace: 'detect-config', args: ['--no-design-system', '--json', 'src/page.html'] },
    { id: 'detect-config-dir-json', verb: 'detect', workspace: 'detect-config', args: ['--json', 'src'] },
    { id: 'detect-config-dir-text', verb: 'detect', workspace: 'detect-config', args: ['src'] },
    { id: 'detect-config-dir-dot', verb: 'detect', workspace: 'detect-config', args: ['--json', '.'] },
    { id: 'detect-config-inline-json', verb: 'detect', workspace: 'detect-config', args: ['--json', 'src/inline.html'] },
    { id: 'detect-config-inline-disabled', verb: 'detect', workspace: 'detect-config', args: ['--no-inline-ignores', '--json', 'src/inline.html'] },
    { id: 'detect-config-css-json', verb: 'detect', workspace: 'detect-config', args: ['--json', 'src/styles.css'] },
    { id: 'detect-config-css-text', verb: 'detect', workspace: 'detect-config', args: ['src/styles.css'] },
    { id: 'detect-config-vendor-ignored', verb: 'detect', workspace: 'detect-config', args: ['--json', 'src/vendor/ignored.html'] },
    { id: 'detect-config-from-subdir', verb: 'detect', workspace: 'detect-config', cwd: 'src', args: ['--json', 'page.html'] },
    // detector.extensions in directory walks (#822)
    { id: 'detect-config-extensions-dir-json', verb: 'detect', workspace: 'detect-extensions', args: ['--json', '--no-design-system', 'app/views'] },
    { id: 'detect-config-extensions-file-json', verb: 'detect', workspace: 'detect-extensions', args: ['--json', '--no-design-system', 'app/views/first.html.erb'] },
    { id: 'detect-config-extensions-dir-no-config', verb: 'detect', workspace: 'detect-extensions', args: ['--no-config', '--json', 'app/views'] },
    // #884 with #795: a configured html-engine extension is not regex-only, so
    // the text run prints no note; without the config the same file goes to the
    // regex engine and is counted.
    { id: 'detect-config-extensions-dir-text', verb: 'detect', workspace: 'detect-extensions', args: ['--no-design-system', 'app/views'] },
    { id: 'detect-config-extensions-file-text-no-config', verb: 'detect', workspace: 'detect-extensions', args: ['--no-config', '--no-design-system', 'app/views/first.html.erb'] },
    // A file in a separate git repo must not pick up the start folder's DESIGN.md
    // or `.impeccable/config.json` when it carries its own.
    {
      id: 'detect-config-cross-project', verb: 'detect', workspace: 'detect-config',
      setup: (ws) => {
        const other = path.join(ws, 'other-repo');
        fs.mkdirSync(path.join(other, '.git'), { recursive: true });
        fs.mkdirSync(path.join(other, '.impeccable'), { recursive: true });
        fs.writeFileSync(path.join(other, '.impeccable', 'config.json'), '{}\n');
        fs.copyFileSync(
          path.join(FIXTURES, 'blinking-cursor.html'),
          path.join(other, 'blinking-cursor.html'),
        );
      },
      args: ['--json', 'other-repo/blinking-cursor.html'],
    },

    // #1001: CSS var() fallbacks in a declared font stack are real design
    // system fonts, not variable names split at the fallback comma.
    {
      id: 'detect-design-font-var-fallback-json', verb: 'detect',
      setup: (ws) => {
        fs.writeFileSync(path.join(ws, 'package.json'), '{"name":"font-fallback"}\n');
        fs.writeFileSync(
          path.join(ws, 'DESIGN.md'),
          '---\ntypography:\n  body:\n    fontFamily: "var(--font-jakarta, \'Plus Jakarta Sans\'), ui-sans-serif, sans-serif"\n---\n# Typography\n',
        );
        fs.writeFileSync(
          path.join(ws, 'index.html'),
          '<style>body { font-family: \'Plus Jakarta Sans\', sans-serif; }</style>\n<p>Declared type</p>\n',
        );
      },
      args: ['--json', 'index.html'],
    },

    // #1087: a linked stylesheet that detector.ignoreFiles waives is not
    // reported again under the page that links it; the page's own <style>
    // still is.
    ...[
      ['detect-linked-sheet-dir-json', null, '.'],
      ['detect-linked-sheet-dir-ignored-json', ['vendor/**'], '.'],
      ['detect-linked-sheet-file-ignored-json', ['vendor/**'], 'index.html'],
    ].map(([id, ignoreFiles, target]) => ({
      id, verb: 'detect',
      setup: (ws) => {
        fs.writeFileSync(path.join(ws, 'package.json'), '{"name":"linked-sheet"}\n');
        fs.mkdirSync(path.join(ws, 'vendor'));
        fs.writeFileSync(
          path.join(ws, 'index.html'),
          '<!doctype html><html lang="en"><head><meta charset="utf-8"><title>mock</title>\n<style>.band { background: repeating-linear-gradient(45deg, #111 0 10px, #eee 10px 20px); }</style>\n<link rel="stylesheet" href="vendor/lib.css"></head><body><main><h1>Mock</h1></main></body></html>\n',
        );
        fs.writeFileSync(
          path.join(ws, 'vendor', 'lib.css'),
          '.unused-text { background-image: linear-gradient(90deg, #f00, #00f); background-clip: text; -webkit-background-clip: text; color: transparent; }\n',
        );
        if (ignoreFiles) {
          fs.mkdirSync(path.join(ws, '.impeccable'));
          fs.writeFileSync(
            path.join(ws, '.impeccable', 'config.json'),
            JSON.stringify({ detector: { ignoreFiles } }) + '\n',
          );
        }
      },
      args: ['--json', target],
    })),

    // `**/` must match root and nested paths without swallowing adjacent names.
    {
      id: 'detect-ignore-globstar-directory-boundary-json', verb: 'detect',
      setup: (ws) => {
        fs.writeFileSync(path.join(ws, 'package.json'), '{"name":"globstar-ignore"}\n');
        fs.mkdirSync(path.join(ws, 'docs'), { recursive: true });
        fs.mkdirSync(path.join(ws, '.impeccable'));
        fs.writeFileSync(
          path.join(ws, '.impeccable', 'config.json'),
          JSON.stringify({ detector: { ignoreFiles: ['**/index.html'] } }) + '\n',
        );
        const html = '<style>.card { border-left: 4px solid #ff0000; border-radius: 10px; }</style>\n<div class="card">Card</div>\n';
        for (const file of ['index.html', 'docs/index.html', 'safeindex.html', 'docs/safeindex.html']) {
          fs.writeFileSync(path.join(ws, file), html);
        }
      },
      args: ['--json', '.'],
    },

    // A DESIGN.md that declares a purple switches ai-color-palette's
    // purple/violet forms off for its project, in the static and the regex
    // engines alike, and text mode says so; a DESIGN.md without one changes
    // nothing (corpus decision r3-23-ai-color-palette-brand-hue).
    ...['purple', 'blue'].flatMap((hue) => ['json', 'text'].map((mode) => ({
      id: `detect-design-${hue}-${mode}`, verb: 'detect',
      setup: (ws) => stageBrandProject(ws, hue === 'purple' ? '#5c2d91' : '#1a4d8f'),
      args: mode === 'json' ? ['--json', 'src'] : ['src'],
    }))),

    // detect --before / --kept (#1291): the wiring of a static HTML page,
    // saved under .impeccable/wiring/ and compared after a rewrite.
    {
      id: 'detect-wiring-before-kept-rewrite', verb: 'detect',
      setup: stageWiringPage,
      files: ['.impeccable/wiring/**'],
      steps: [
        { args: ['--before', 'page.html'] },
        {
          setup: (ws) => fs.copyFileSync(WIRING_AFTER, path.join(ws, 'page.html')),
          args: ['--kept', 'page.html'],
        },
        { args: ['--kept', '--json', 'page.html'] },
      ],
    },
    {
      id: 'detect-wiring-before-kept-unchanged', verb: 'detect',
      setup: stageWiringPage,
      steps: [
        { args: ['--before', '--json', 'page.html'] },
        { args: ['--kept', './page.html'] },
        { args: ['--kept', '--json', 'page.html'] },
      ],
    },
    {
      id: 'detect-wiring-kept-no-inventory', verb: 'detect',
      setup: stageWiringPage,
      args: ['--kept', 'page.html'],
    },

    // detect --fix: dry-run unified diff by default, --write to apply, --rule
    // to scope, --json structured output, and full parity with detect's
    // config/inline ignores. All 6 allowlisted rules (including dark-glow and
    // gradient-text) are enabled by default.
    {
      id: 'detect-fix-dry-run', verb: 'detect',
      setup: stageDetectFixPage,
      args: ['--fix', 'page.html'],
      files: ['page.html'],
    },
    {
      id: 'detect-fix-json', verb: 'detect',
      setup: stageDetectFixPage,
      args: ['--fix', '--json', 'page.html'],
      files: ['page.html'],
    },
    {
      id: 'detect-fix-write', verb: 'detect',
      setup: stageDetectFixPage,
      args: ['--fix', '--write', 'page.html'],
      files: ['page.html'],
    },
    {
      id: 'detect-fix-rule-scope', verb: 'detect',
      setup: stageDetectFixPage,
      args: ['--fix', '--rule', 'dark-glow', '--write', 'page.html'],
      files: ['page.html'],
    },
    {
      id: 'detect-fix-respects-ignores', verb: 'detect',
      setup: stageDetectFixIgnoresProject,
      args: ['--fix', '--json', '.'],
      files: ['index.html', 'vendor/ignored.html'],
    },
    {
      id: 'detect-fix-write-without-fix', verb: 'detect',
      setup: stageDetectFixPage,
      args: ['--write', 'page.html'],
    },
    {
      id: 'detect-fix-rule-without-fix', verb: 'detect',
      setup: stageDetectFixPage,
      args: ['--rule', 'dark-glow', 'page.html'],
    },
    {
      id: 'detect-fix-url-error', verb: 'detect',
      args: ['--fix', 'https://example.com'],
    },
    {
      id: 'detect-fix-unknown-flag', verb: 'detect',
      args: ['--fix', '--nope', 'page.html'],
    },
  );

  return out;
}
