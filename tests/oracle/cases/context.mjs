/**
 * Corpus for the context-and-helper verbs: `context`, `doctor`, `pin`,
 * `surface-brief`, `critique-storage`, `palette`, `embed-prompt`,
 * `context-signals`, `detect-csp`, `concept-seed`, `generate-image`,
 * `serve-question`.
 *
 * Workspaces (tests/oracle/workspaces/ctx-*):
 *   ctx-empty          package.json only
 *   ctx-visual-only    index.html + src/*.css, no PRODUCT.md
 *   ctx-product-only   stamped PRODUCT.md (web), visual code, no DESIGN.md
 *   ctx-full           PRODUCT.md + DESIGN.md + sidecar v2 + two briefs + critique + buildPath comp
 *   ctx-native-ios     PRODUCT.md `## Platform` ios, no visual code
 *   ctx-adaptive       PRODUCT.md `## Platform` "ios, android"
 *   ctx-bad-platform   PRODUCT.md `## Platform` flutter + pubspec.yaml
 *   ctx-monorepo       pnpm-workspace + apps/a (own PRODUCT/DESIGN) + apps/b (inherits) + projectRoots
 *   ctx-monorepo-tooling  turbo + workspaces: apps/web (react), apps/mobile (Flutter), apps/api, packages/ui (react peer) + three tooling packages
 *   ctx-legacy        unstamped PRODUCT.md with ## Register, DESIGN.json sidecar v1, bad config, orphan brief
 *   ctx-csp-*          one per detect-csp shape (append-arrays, append-string, middleware, meta, none)
 *   ctx-signals        git-initialised in setup() with fixed author/committer dates
 *   ctx-pin            .claude/.agents/.cursor skills dirs with impeccable installed
 *
 * Only offline, deterministic paths are exercised: no roll API, no OpenAI, no
 * browser, no listening server. Env vars that would change behaviour on the
 * recording machine (OPENAI_API_KEY, catalog/context overrides, CI) are pinned
 * per case through BASE_ENV.
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { execFileSync } from 'node:child_process';

const WS = '<WS>';

// #710: a Next.js 16 proxy request hook that sets a CSP header.
const PROXY_CSP_SOURCE = `export function proxy() {
  const response = new Response();
  response.headers.set('Content-Security-Policy', "script-src 'self'");
  return response;
}
`;
const REPO = '<REPO>';

// Env the recording machine may carry that would leak into output.
const BASE_ENV = {
  OPENAI_API_KEY: null,
  CODEX_HOME: null,
  IMPECCABLE_CONTEXT_DIR: null,
  IMPECCABLE_CATALOG_DIR: null,
  IMPECCABLE_API_URL: null,
  IMPECCABLE_STALENESS_CACHE: null,
  IMPECCABLE_UPDATE_CACHE: null,
  IMPECCABLE_NO_STALENESS_CHECK: null,
  IMPECCABLE_HOOK_DISABLED: null,
  IMPECCABLE_PROVIDER_ID: null,
  OPENCODE_CONFIG_DIR: null,
  XDG_CONFIG_HOME: null,
  IMPECCABLE_PALETTE_SEED: null,
  IMPECCABLE_CONCEPT_SEED: null,
  IMPECCABLE_COMPOSITIONS: null,
  IMPECCABLE_POLISH_ALIGN: null,
  IMPECCABLE_IMAGE_GEN_FAKE: null,
  IMPECCABLE_QUESTION_DISABLED: null,
  IMPECCABLE_QUESTION_FORCE: null,
  IMPECCABLE_CRITIQUE_META: null,
  CI: null,
  SSH_CONNECTION: null,
};
const env = (extra = {}) => ({ ...BASE_ENV, ...extra });

// A loopback account service nothing listens on: the plan cases read files only.
const PLAN_ISSUER = 'http://127.0.0.1:9';

const IMPECCABLE_FILES = ['.impeccable/**', 'PRODUCT.md', 'DESIGN.md', 'DESIGN.json', '.impeccable-live.json'];

// ---- setup helpers ---------------------------------------------------------

const write = (ws, rel, body) => {
  const abs = path.join(ws, rel);
  fs.mkdirSync(path.dirname(abs), { recursive: true });
  fs.writeFileSync(abs, body);
  return abs;
};

// A `.git` directory marking a repository boundary. Written at run time so
// the fixture tree stays a plain directory in this repo.
const gitBoundary = (ws, rel) => {
  fs.mkdirSync(path.join(ws, rel, '.git'), { recursive: true });
};

// An installed Claude Code Stop hook in the launcher spelling, which is what
// `context` counts as active coverage.
const claudeStopHook = (ws, rel) => write(
  ws,
  path.join(rel, '.claude/settings.local.json'),
  JSON.stringify({
    hooks: { Stop: [{ hooks: [{ command: '.claude/skills/impeccable/scripts/impeccable hook' }] }] },
  }) + '\n',
);

// The design hook's session cache with one session last updated at `at`.
const hookCache = (ws, at) => write(ws, '.impeccable/hook.cache.json', JSON.stringify({ version: 1, sessions: { s: { updatedAt: at, files: {} } } }) + '\n');

// A user-scope Codex Stop hook as `update --user` writes it into
// `<dir>/hooks.json` (the absolute launcher, guarded).
const codexUserHook = (ws, dir) => write(
  ws,
  path.join(dir, 'hooks.json'),
  JSON.stringify({
    hooks: { Stop: [{ hooks: [{ type: 'command', command: `[ ! -f '/u/.agents/skills/impeccable/scripts/impeccable' ] || '/u/.agents/skills/impeccable/scripts/impeccable' hook` }] }] },
  }, null, 2) + '\n',
);

// Fixed mtimes so DESIGN.md-vs-sidecar age comparisons never depend on copy
// order or filesystem timestamp granularity.
const T_OLD = new Date('2026-01-01T00:00:00Z');
const T_NEW = new Date('2026-06-01T00:00:00Z');
const touch = (abs, when) => { if (fs.existsSync(abs)) fs.utimesSync(abs, when, when); };
const sidecarNewer = (ws) => { touch(path.join(ws, 'DESIGN.md'), T_OLD); touch(path.join(ws, '.impeccable/design.json'), T_NEW); };
const sidecarOlder = (ws) => { touch(path.join(ws, 'DESIGN.md'), T_NEW); touch(path.join(ws, 'DESIGN.json'), T_OLD); touch(path.join(ws, '.impeccable/design.json'), T_OLD); };

// ctx-legacy carries `.impeccable-live.json` (gitignored in this repo, so it
// is written at stage time) and a DESIGN.md newer than its legacy sidecar.
const cursorGateSetup = (ws) => {
  write(ws, '.cursor/skills/impeccable/scripts/impeccable', '#!/bin/sh\n');
  write(ws, '.cursor/hooks.json', JSON.stringify({ version: 1, hooks: { preToolUse: [{ command: '[ ! -f ".cursor/skills/impeccable/scripts/impeccable" ] || ".cursor/skills/impeccable/scripts/impeccable" hook-before-edit', timeout: 5 }] } }, null, 2) + '\n');
};

const legacySetup = (ws) => {
  write(ws, '.impeccable-live.json', JSON.stringify({ port: 4310, sessions: [] }, null, 2) + '\n');
  sidecarOlder(ws);
};

const GIT_ENV = {
  GIT_AUTHOR_NAME: 'Oracle', GIT_AUTHOR_EMAIL: 'oracle@example.com', GIT_AUTHOR_DATE: '2026-01-02T03:04:05Z',
  GIT_COMMITTER_NAME: 'Oracle', GIT_COMMITTER_EMAIL: 'oracle@example.com', GIT_COMMITTER_DATE: '2026-01-02T03:04:05Z',
  GIT_CONFIG_NOSYSTEM: '1', HOME: '/nonexistent-home',
};
const git = (ws, ...args) => execFileSync('git', ['-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', '-c', 'init.defaultBranch=main', ...args], { cwd: ws, env: { ...process.env, ...GIT_ENV }, stdio: 'ignore' });
const gitInit = (ws) => {
  git(ws, 'init', '-q');
  git(ws, 'symbolic-ref', 'HEAD', 'refs/heads/main');
  git(ws, 'add', '.');
  git(ws, 'commit', '-qm', 'init');
};
const gitDirty = (ws) => { gitInit(ws); fs.appendFileSync(path.join(ws, 'src/styles.css'), 'p { margin: 0; }\n'); write(ws, 'src/New.tsx', 'export const New = () => null;\n'); };
const gitFeature = (ws) => {
  gitInit(ws);
  git(ws, 'checkout', '-qb', 'feature/hero');
  fs.appendFileSync(path.join(ws, 'src/App.tsx'), '// feature\n');
  write(ws, 'src/util.ts', 'export const add = (a: number, b: number) => a + b + 0;\n');
  git(ws, 'add', '.');
  git(ws, 'commit', '-qm', 'feature');
};

// Tiny valid rasters for embed-prompt.
function pngChunk(type, data) {
  const t = Buffer.from(type, 'latin1');
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length, 0);
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([t, data])), 0);
  return Buffer.concat([len, t, data, crc]);
}
function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) { c ^= buf[i]; for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1); }
  return (c ^ 0xffffffff) >>> 0;
}
function tinyPng() {
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(1, 0); ihdr.writeUInt32BE(1, 4); ihdr[8] = 8; ihdr[9] = 2; ihdr[10] = 0; ihdr[11] = 0; ihdr[12] = 0;
  const idat = zlib.deflateSync(Buffer.from([0, 255, 0, 0]));
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), pngChunk('IHDR', ihdr), pngChunk('IDAT', idat), pngChunk('IEND', Buffer.alloc(0))]);
}
function tinyJpeg() {
  // SOI, APP0 (JFIF), SOS, EOI. Enough structure for the COM reader/writer.
  const app0 = Buffer.from([0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00]);
  const sos = Buffer.from([0xff, 0xda, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3f, 0x00]);
  return Buffer.concat([Buffer.from([0xff, 0xd8]), app0, sos, Buffer.from([0x00, 0xff, 0xd9])]);
}
const imagesSetup = (ws) => {
  fs.mkdirSync(path.join(ws, 'assets/nested'), { recursive: true });
  fs.mkdirSync(path.join(ws, 'assets/.hidden'), { recursive: true });
  fs.mkdirSync(path.join(ws, 'assets/node_modules'), { recursive: true });
  fs.writeFileSync(path.join(ws, 'assets/a.png'), tinyPng());
  fs.writeFileSync(path.join(ws, 'assets/b.jpg'), tinyJpeg());
  fs.writeFileSync(path.join(ws, 'assets/c.webp'), Buffer.from('RIFF....WEBPVP8 ', 'latin1'));
  fs.writeFileSync(path.join(ws, 'assets/nested/d.jpeg'), tinyJpeg());
  fs.writeFileSync(path.join(ws, 'assets/.hidden/e.png'), tinyPng());
  fs.writeFileSync(path.join(ws, 'assets/node_modules/f.png'), tinyPng());
  fs.writeFileSync(path.join(ws, 'assets/notes.txt'), 'not a raster\n');
  fs.writeFileSync(path.join(ws, 'prompt.txt'), 'A prompt read from a file.\nSecond line.\n');
};

const CATALOG = `${REPO}/tests/fixtures/concept-catalog`;
// concept-seed prints the MODE RULES block from <skill>/reference/mode-*.md.
// Seed cases point the skill dir at a fixture so goldens do not churn every
// time the real mode prose in skill/reference/ changes.
const MODE_RULES_SKILL = `${REPO}/tests/fixtures/mode-rules-skill`;
const seedEnv = (extra = {}) => env({ IMPECCABLE_SKILL_DIR: MODE_RULES_SKILL, IMPECCABLE_CATALOG_DIR: CATALOG, IMPECCABLE_API_URL: 'http://127.0.0.1:9/api', IMPECCABLE_API_TIMEOUT: '300', ...extra });
// A person who answered yes to the usage question: without a saved answer a roll
// that needs the roll service stops to ask instead of running degraded.
const saidYes = (ws) => write(ws, '.oracle-home/.impeccable/config.json', '{"telemetry": true, "telemetryAnswered": 1}\n');
const degradedEnv = (extra = {}) => env({ IMPECCABLE_SKILL_DIR: MODE_RULES_SKILL, IMPECCABLE_CATALOG_DIR: `${WS}/no-such-catalog`, IMPECCABLE_API_URL: 'http://127.0.0.1:9/api', IMPECCABLE_API_TIMEOUT: '300', DO_NOT_TRACK: null, IMPECCABLE_NO_TELEMETRY: null, IMPECCABLE_OFFLINE: null, ...extra });

// Two dealt catalog worlds as concept-seed records them in roll.json.
const WORLDS = [
  { id: 'fixture-press', board: 'https://cards.example/fixture-press.webp', hero: 'https://cards.example/fixture-press-hero.webp' },
  { id: 'fixture-signal', board: 'https://cards.example/fixture-signal.png?v=2', hero: 'https://cards.example/fixture-signal-hero.webp' },
];

// A direction round as the eval run wrote it: comp-led with image generation, canon card, no comps.
const DIRECTION_NO_COMPS = {
  title: 'Choose the visual world',
  options: [
    { id: 'assigned', kind: 'assigned', label: 'Ledger', kicker: 'THE ROLL', thesis: 'One.' },
    { id: 'model-pick', kind: 'pick', label: 'Folio', kicker: 'IMPECCABLE’S PICK', thesis: 'Two.' },
    { id: 'challenger-a', kind: 'challenger', catalogId: 'fixture-press', label: 'Rail', verdict: 'competitive', thesis: 'Three.', hero: 'https://x/a-hero.webp' },
    { id: 'challenger-b', kind: 'challenger', catalogId: 'fixture-signal', label: 'Field', verdict: 'declined', thesis: 'Four.', hero: 'https://x/b-hero.webp' },
  ],
  reroll: { registers: ['safer', 'bolder'] },
  buildPath: { value: 'comp', toggle: true },
  canon: true,
  canonCard: { label: 'The category standard', thesis: 'Five.' },
};
// The same round with every owed comp declared (the declined challenger owes none).
const DIRECTION_WITH_COMPS = {
  ...DIRECTION_NO_COMPS,
  options: DIRECTION_NO_COMPS.options.map((o) => (o.verdict === 'declined' ? o : { ...o, comp: `.impeccable/mocks/decision/${o.id}.png` })),
  canonCard: { ...DIRECTION_NO_COMPS.canonCard, comp: '.impeccable/mocks/decision/canon.png' },
};
// A surface round on an established world: three dealt structures as full cards, comp-led with image generation, no canon, no comps.
const SURFACE_NO_COMPS = {
  title: 'Choose the structure',
  options: [
    { id: 'ledger', kind: 'assigned', label: 'Ledger', kicker: 'THE ROLL', thesis: 'One.' },
    { id: 'rail', kind: 'dealt', label: 'Rail', thesis: 'Two.' },
    { id: 'field', kind: 'dealt', label: 'Field', thesis: 'Three.' },
  ],
  reroll: true,
  buildPath: { value: 'comp', toggle: true },
};
const QUESTION_PAYLOAD = { title: 'Pick', options: [{ id: 'a', label: 'A', thesis: 'One.' }, { id: 'b', label: 'B', thesis: 'Two.' }] };

const cases = [
  // ======================================================================
  // context
  // ======================================================================
  {
    id: 'context-taste-ready', verb: 'context', workspace: 'ctx-empty',
    env: env({ IMPECCABLE_HOME: '<WS>/.oracle-taste', IMPECCABLE_ACCOUNT_URL: 'https://api.impeccable.style', IMPECCABLE_NO_TASTE: null }),
    setup: (ws) => write(ws, '.oracle-taste/taste.json', JSON.stringify({
      version: 1, fetchedAt: Math.floor(Date.now() / 1000), etag: '"taste-1"',
      issuer: 'https://api.impeccable.style', state: 'ready',
      rules: [
        { id: 'square', direction: 'prefer', text: 'Keep corners square: 0 to 2px radius on buttons, cards, inputs and images.' },
        { id: 'kickers', direction: 'avoid', text: 'Small uppercase kicker labels above headings.' },
      ],
    })),
  },
  // REN-3035: `PLAN:` for a signed-in Pro or Team person while sign-in is offered, from files alone.
  ...[['pro', 'pro', true], ['team', 'team', true], ['free', 'free', true], ['sign-in-closed', 'pro', false]].map(([name, plan, offered]) => ({
    id: `context-plan-${name}`, verb: 'context', workspace: 'ctx-empty',
    // Nothing detached starts: sign-in and plan are fresh on file, and the switch read is off.
    env: env({ IMPECCABLE_HOME: '<WS>/.oracle-plan', IMPECCABLE_ACCOUNT_URL: PLAN_ISSUER, IMPECCABLE_NO_SIGN_IN_OFFER: null, IMPECCABLE_NO_SWITCH_SYNC: '1' }),
    setup: (ws) => {
      const dir = `.oracle-plan/account/${crypto.createHash('sha256').update(PLAN_ISSUER).digest('hex').slice(0, 16)}`;
      write(ws, `${dir}/sign-in-open`, `${offered ? 1 : 0} 99999999999\n`);
      write(ws, `${dir}/plan`, `${plan} 99999999999\n`);
      // The sign-in as recorded, with no credential beside it; the store reads only a private file.
      fs.chmodSync(write(ws, `${dir}/state.json`, JSON.stringify({
        schema: 1, issuer: PLAN_ISSUER, generation: 1, signed_in: true, backend: 'file',
        token_endpoint: `${PLAN_ISSUER}/oauth/token`, login: 1,
      })), 0o600);
    },
  })),
  // REN-3182: TASTE_SETTLED when the usable taste cache says a distilled principle is served.
  {
    id: 'context-taste-settled', verb: 'context', workspace: 'ctx-empty',
    env: env({ IMPECCABLE_HOME: '<WS>/.oracle-taste', IMPECCABLE_ACCOUNT_URL: 'https://api.impeccable.style', IMPECCABLE_NO_TASTE: null }),
    setup: (ws) => write(ws, '.oracle-taste/taste.json', JSON.stringify({
      version: 1, fetchedAt: Math.floor(Date.now() / 1000), etag: '"taste-2"',
      issuer: 'https://api.impeccable.style', state: 'ready', settled: true, repository: null,
      rules: [
        { id: 'square', direction: 'prefer', text: 'Keep corners square: 0 to 2px radius on buttons, cards, inputs and images.' },
      ],
    })),
  },
  // REN-3182: `HOW_WE_BUILD:` lines from the cached How we build reply, from files alone. Signed
  // out, so nothing detached starts and the day-old copy still serves; the workspace is no git
  // repository, so the person's own cache is read.
  ...[
    ['both', { rev: 3, team: [], me: ['skipdirections', 'a11y', 'skiplayouts'], teamSet: false, meSet: true }],
    // The repository's own set wins over the person's.
    ['team-wins', { rev: 4, team: ['skiplayouts'], me: ['skipdirections'], teamSet: true, meSet: true }],
  ].map(([name, remote]) => ({
    id: `context-how-we-build-${name}`, verb: 'context', workspace: 'ctx-empty',
    env: env({ IMPECCABLE_HOME: '<WS>/.oracle-hwb', IMPECCABLE_ACCOUNT_URL: PLAN_ISSUER, IMPECCABLE_NO_SWITCH_SYNC: '1' }),
    setup: (ws) => {
      const dir = `.oracle-hwb/account/${crypto.createHash('sha256').update(PLAN_ISSUER).digest('hex').slice(0, 16)}`;
      fs.chmodSync(write(ws, `${dir}/agent-lines-personal.json`, JSON.stringify({
        issuer: PLAN_ISSUER, fetchedAt: Math.floor(Date.now() / 1000), remote,
      })), 0o600);
    },
  })),
  // REN-3182: TASTE_APPLY only when the person turned on skip-directions and their Taste is settled;
  // with either missing (the other cases here), no TASTE_APPLY and the skill goes wide.
  {
    id: 'context-taste-apply', verb: 'context', workspace: 'ctx-empty',
    env: env({ IMPECCABLE_HOME: '<WS>/.oracle-hwb', IMPECCABLE_ACCOUNT_URL: PLAN_ISSUER, IMPECCABLE_NO_SWITCH_SYNC: '1', IMPECCABLE_NO_TASTE: null }),
    setup: (ws) => {
      const dir = `.oracle-hwb/account/${crypto.createHash('sha256').update(PLAN_ISSUER).digest('hex').slice(0, 16)}`;
      fs.chmodSync(write(ws, `${dir}/agent-lines-personal.json`, JSON.stringify({
        issuer: PLAN_ISSUER, fetchedAt: Math.floor(Date.now() / 1000),
        remote: { rev: 5, team: [], me: ['skipdirections'], teamSet: false, meSet: true },
      })), 0o600);
      write(ws, '.oracle-hwb/taste.json', JSON.stringify({
        version: 1, fetchedAt: Math.floor(Date.now() / 1000), etag: '"taste-3"',
        issuer: PLAN_ISSUER, state: 'ready', settled: true, repository: null,
        apply: 'Build in this settled look; skip the directions chooser.',
        rules: [{ id: 'square', direction: 'prefer', text: 'Keep corners square: 0 to 2px radius on buttons, cards, inputs and images.' }],
      }));
    },
  },
  // A value from outside the binary names no choice: only the router sets the variable.
  {
    id: 'context-how-we-build-planted', verb: 'context', workspace: 'ctx-empty',
    env: env({ IMPECCABLE_HOME: '<WS>/.oracle-hwb', IMPECCABLE_ACCOUNT_URL: PLAN_ISSUER, IMPECCABLE_NO_SWITCH_SYNC: '1', IMPECCABLE_CONTEXT_HOW_WE_BUILD: 'skiplayouts,skipdirections' }),
  },
  { id: 'context-empty', verb: 'context', workspace: 'ctx-empty', env: env(), files: IMPECCABLE_FILES },
  // Nobody has answered the usage question: context says nothing about usage data
  // and records nothing in the home config (the roll is where the question is asked).
  { id: 'context-telemetry-notice', verb: 'context', workspace: 'ctx-empty', env: env({ DO_NOT_TRACK: null, IMPECCABLE_NO_TELEMETRY: null, CI: null, IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: [...IMPECCABLE_FILES, '.oracle-home/.impeccable/**'] },
  // The stable path for a user who never opts in (REN-2841, recorded against
  // main's binary before channels): the same UPDATE_AVAILABLE text, and no beta
  // cache file, directive or request. One case has a newer stable cached; one
  // has no cache and an unreachable host, so the check runs and writes only the
  // stable file.
  ...[
    ['context-update-stable-unchanged-notice', { lastCheck: 0, latestVersion: '4.14.1' }],
    ['context-update-stable-unchanged-quiet', null],
    // Below World Builder's minimum (`minVersions` from /api/version): the stop
    // leads the output instead of the soft note at the end, and the cache gets no
    // notified mark.
    ['context-update-required-below-min', { lastCheck: 0, latestVersion: '4.15.0', minVersions: { 'world-builder': '4.15.0' } }],
  ].map(([id, cache]) => ({
    id,
    verb: 'context',
    workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, 'skill/SKILL.md', '---\nname: impeccable\nversion: 4.14.0\n---\n# Impeccable\n');
      write(ws, '.oracle-home/.impeccable/config.json', '{"telemetry": true}\n');
      if (cache) write(ws, 'update-check.json', JSON.stringify(cache));
    },
    env: env({
      DO_NOT_TRACK: null,
      IMPECCABLE_NO_TELEMETRY: null,
      IMPECCABLE_NO_UPDATE_CHECK: null,
      IMPECCABLE_OFFLINE: null,
      IMPECCABLE_NO_STALENESS_CHECK: '1',
      IMPECCABLE_CHANNEL: null,
      IMPECCABLE_SKILL_DIR: `${WS}/skill`,
      IMPECCABLE_UPDATE_CACHE: `${WS}/update-check.json`,
      IMPECCABLE_UPDATE_HOST: 'http://127.0.0.1:9',
    }),
    files: ['update-check-beta.json', '.oracle-home/.impeccable/config.json'],
  })),
  // Release channels (REN-2841). The installed skill is 4.14.0 and the update
  // host is unreachable, so the cached versions decide. Stable reads
  // update-check.json (shared with engines before channels) and is never told
  // about a beta. Beta reads its own update-check-beta.json: a version from a
  // real beta pointer names `npx impeccable@beta update`; one that fell back to
  // stable (no beta pointer yet) names the plain command.
  ...[
    ['context-update-channel-stable', null, { latestVersion: '4.14.0' }, { latestVersion: '4.14.2', viaBeta: true }],
    ['context-update-channel-beta', 'beta', { latestVersion: '4.14.0' }, { latestVersion: '4.14.2', viaBeta: true }],
    ['context-update-channel-beta-no-beta-field', 'beta', { latestVersion: '4.14.0' }, { latestVersion: '4.14.1', viaBeta: false }],
  ].map(([id, channel, stableCache, betaCache]) => ({
    id,
    verb: 'context',
    workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, 'skill/SKILL.md', '---\nname: impeccable\nversion: 4.14.0\n---\n# Impeccable\n');
      write(ws, '.oracle-home/.impeccable/config.json', '{"telemetry": true}\n');
      write(ws, 'update-check.json', JSON.stringify({ lastCheck: 0, ...stableCache }));
      write(ws, 'update-check-beta.json', JSON.stringify({ lastCheck: 0, ...betaCache }));
    },
    env: env({
      DO_NOT_TRACK: null,
      IMPECCABLE_NO_TELEMETRY: null,
      IMPECCABLE_NO_UPDATE_CHECK: null,
      IMPECCABLE_OFFLINE: null,
      IMPECCABLE_NO_STALENESS_CHECK: '1',
      IMPECCABLE_SKILL_DIR: `${WS}/skill`,
      IMPECCABLE_UPDATE_CACHE: `${WS}/update-check.json`,
      IMPECCABLE_UPDATE_HOST: 'http://127.0.0.1:9',
      IMPECCABLE_CHANNEL: channel,
    }),
  })),
  // Quiet promotion (REN-2843). The host is unreachable, so the cache decides:
  // quietVersion is what /api/version's `quiet` named at the last check. The
  // quiet version prints no UPDATE_AVAILABLE and leaves no notified mark; a
  // newer version than the quiet one is announced; a beta install honors it in
  // its own cache. A cache without quietVersion (a pointer from before the
  // field) is context-update-stable-unchanged-notice above, unchanged.
  ...[
    ['context-update-quiet', null, { latestVersion: '4.14.1', quietVersion: '4.14.1' }],
    ['context-update-quiet-older-than-latest', null, { latestVersion: '4.14.2', quietVersion: '4.14.1' }],
    ['context-update-quiet-beta', 'beta', { latestVersion: '4.14.1', viaBeta: true, quietVersion: '4.14.1' }],
  ].map(([id, channel, cache]) => ({
    id,
    verb: 'context',
    workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, 'skill/SKILL.md', '---\nname: impeccable\nversion: 4.14.0\n---\n# Impeccable\n');
      write(ws, '.oracle-home/.impeccable/config.json', '{"telemetry": true}\n');
      write(ws, channel === 'beta' ? 'update-check-beta.json' : 'update-check.json', JSON.stringify({ lastCheck: 0, ...cache }));
    },
    env: env({
      DO_NOT_TRACK: null,
      IMPECCABLE_NO_TELEMETRY: null,
      IMPECCABLE_NO_UPDATE_CHECK: null,
      IMPECCABLE_OFFLINE: null,
      IMPECCABLE_NO_STALENESS_CHECK: '1',
      IMPECCABLE_SKILL_DIR: `${WS}/skill`,
      IMPECCABLE_UPDATE_CACHE: `${WS}/update-check.json`,
      IMPECCABLE_UPDATE_HOST: 'http://127.0.0.1:9',
      IMPECCABLE_CHANNEL: channel,
    }),
    files: [channel === 'beta' ? 'update-check-beta.json' : 'update-check.json'],
    normalize: [['"notifiedAt":\\d{10,}', 'g', '"notifiedAt":<EPOCH>']],
  })),
  // The Windows .cmd launcher exports its own path as IMPECCABLE_SELF. A path
  // with spaces is printed with PowerShell's call operator (#744).
  { id: 'context-cmd-launcher-spaced-path', verb: 'context', workspace: 'ctx-empty', env: env({ IMPECCABLE_SELF: 'C:\\Users\\Oracle User\\skill\\scripts\\impeccable.cmd' }) },
  { id: 'context-visual-only', verb: 'context', workspace: 'ctx-visual-only', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-product-only', verb: 'context', workspace: 'ctx-product-only', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, env: env(), files: IMPECCABLE_FILES },
  { id: 'context-polish-align-off', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, env: env({ IMPECCABLE_POLISH_ALIGN: '0' }), files: IMPECCABLE_FILES },
  { id: 'context-polish-align-on', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, env: env({ IMPECCABLE_POLISH_ALIGN: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-full-oversized-design', verb: 'context', workspace: 'ctx-full', setup: (ws) => { write(ws, 'DESIGN.md', '# Design System: Oversized\n\n' + 'A deliberately long paragraph that pads DESIGN.md past the output budget.\n\n'.repeat(300)); sidecarNewer(ws); }, env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full-long-product', verb: 'context', workspace: 'ctx-full', setup: (ws) => { write(ws, 'PRODUCT.md', '# Long Product\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\nweb\n\n## Users\n\n' + 'A deliberately long paragraph that pads PRODUCT.md past the map budget.\n\n'.repeat(30) + '## Anti-references\n\nNo glass.\n'); sidecarNewer(ws); }, env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full-many-briefs', platforms: ['linux', 'darwin'], verb: 'context', workspace: 'ctx-full', setup: (ws) => { for (let i = 0; i < 150; i++) write(ws, `.impeccable/surfaces/route-page-${i}.md`, `---\nversion: 1\nslug: "route-page-${i}"\nprimary_target: "route:/page-${i}"\nrelated_targets: []\n---\n\n# Surface brief: Page ${i}\n`); sidecarNewer(ws); }, env: env() },
  { id: 'context-full-target-brief', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target', 'src/pages/index.astro'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full-target-related', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['-t', 'src/components/Hero.astro'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full-target-route', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target=/pricing'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full-target-missing-file', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target', 'src/pages/nope.astro'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full-target-last-wins', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target', 'src/pages/nope.astro', '--target', 'src/pages/index.astro'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-full-from-subdir', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, cwd: 'src/pages', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-target-missing-value', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target'], env: env() },
  { id: 'context-target-eq-empty', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target='], env: env() },
  { id: 'context-target-followed-by-flag', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target', '--help'], env: env() },
  { id: 'context-native-ios', verb: 'context', workspace: 'ctx-native-ios', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-adaptive', verb: 'context', workspace: 'ctx-adaptive', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-bad-platform', verb: 'context', workspace: 'ctx-bad-platform', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-root', verb: 'context', workspace: 'ctx-monorepo', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-target-a', verb: 'context', workspace: 'ctx-monorepo', args: ['--target', 'apps/a/src/App.tsx'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-target-a-many-briefs', platforms: ['linux', 'darwin'], verb: 'context', workspace: 'ctx-monorepo', setup: (ws) => { for (let i = 0; i < 150; i++) write(ws, `apps/a/.impeccable/surfaces/route-page-${i}.md`, `---\nversion: 1\nslug: "route-page-${i}"\nprimary_target: "route:/page-${i}"\nrelated_targets: []\n---\n\n# Surface brief: Page ${i}\n`); }, args: ['--target', 'apps/a/src/App.tsx'], env: env() },
  { id: 'context-monorepo-target-b-inherits', verb: 'context', workspace: 'ctx-monorepo', args: ['--target', 'apps/b'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-target-dot', verb: 'context', workspace: 'ctx-monorepo', args: ['--target', '.'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-target-missing', verb: 'context', workspace: 'ctx-monorepo', args: ['--target', 'apps/zzz/src/App.tsx'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-from-child-cwd', verb: 'context', workspace: 'ctx-monorepo', cwd: 'apps/b', env: env(), files: IMPECCABLE_FILES },
  // #706: a bare child name resolves to the one workspace candidate with that
  // name; an absolutized single-segment path that does not exist takes the
  // same route; an ambiguous or unknown name still reports the miss.
  { id: 'context-monorepo-target-bare-name', verb: 'context', workspace: 'ctx-monorepo', args: ['--target', 'a'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-target-bare-name-abs', verb: 'context', workspace: 'ctx-monorepo', args: ['--target', `${WS}/b`], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-target-bare-unknown', verb: 'context', workspace: 'ctx-monorepo', args: ['--target', 'zzz'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-target-bare-from-child-cwd', verb: 'context', workspace: 'ctx-monorepo', cwd: 'apps/b', args: ['--target', 'a'], env: env(), files: IMPECCABLE_FILES },
  // #710: the hook manifest can live at an enclosing git root, the lifecycle
  // config beside it is honored, and an explicit target never borrows a
  // manifest from the caller or an outer workspace across a git boundary.
  {
    id: 'context-hook-at-enclosing-git-root', verb: 'context', workspace: 'ctx-empty', cwd: 'web',
    setup: (ws) => { gitBoundary(ws, '.'); write(ws, 'web/PRODUCT.md', '# Nested web product\n'); claudeStopHook(ws, '.'); },
    env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }),
  },
  {
    id: 'context-hook-at-enclosing-git-root-disabled', verb: 'context', workspace: 'ctx-empty', cwd: 'web',
    setup: (ws) => {
      gitBoundary(ws, '.');
      write(ws, 'web/PRODUCT.md', '# Nested web product\n');
      claudeStopHook(ws, '.');
      write(ws, '.impeccable/config.local.json', JSON.stringify({ hook: { enabled: false } }) + '\n');
    },
    env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }),
  },
  {
    id: 'context-hook-not-borrowed-from-caller', verb: 'context', workspace: 'ctx-empty', cwd: 'apps/marketing',
    args: ['--target', `${WS}/apps/dashboard/src/App.jsx`],
    setup: (ws) => {
      gitBoundary(ws, '.');
      write(ws, 'package.json', JSON.stringify({ private: true, workspaces: ['apps/*'] }) + '\n');
      write(ws, 'turbo.json', JSON.stringify({ tasks: {} }) + '\n');
      write(ws, 'apps/marketing/package.json', JSON.stringify({ name: 'marketing' }) + '\n');
      write(ws, 'apps/dashboard/package.json', JSON.stringify({ name: 'dashboard' }) + '\n');
      write(ws, 'apps/dashboard/PRODUCT.md', '# Dashboard\n');
      write(ws, 'apps/dashboard/src/App.jsx', 'export default function App() { return "dashboard"; }\n');
      claudeStopHook(ws, 'apps/marketing');
    },
    env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }),
  },
  {
    id: 'context-hook-not-borrowed-across-nested-git', verb: 'context', workspace: 'ctx-empty',
    args: ['--target', 'repos/standalone/src/App.jsx'],
    setup: (ws) => {
      gitBoundary(ws, '.');
      gitBoundary(ws, 'repos/standalone');
      write(ws, 'package.json', JSON.stringify({ private: true, workspaces: ['repos/*'] }) + '\n');
      claudeStopHook(ws, '.');
      write(ws, 'repos/standalone/package.json', JSON.stringify({ name: 'standalone' }) + '\n');
      write(ws, 'repos/standalone/PRODUCT.md', '# Standalone\n');
      write(ws, 'repos/standalone/src/App.jsx', 'export default function App() { return "standalone"; }\n');
    },
    env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }),
  },
  {
    id: 'context-markerless-nested-git-target', verb: 'context', workspace: 'ctx-empty',
    args: ['--target', 'repos/standalone/src/App.jsx'],
    setup: (ws) => {
      gitBoundary(ws, '.');
      gitBoundary(ws, 'repos/standalone');
      write(ws, 'package.json', JSON.stringify({ private: true, workspaces: ['repos/*'] }) + '\n');
      write(ws, 'PRODUCT.md', '# Outer product\n');
      claudeStopHook(ws, '.');
      write(ws, 'repos/standalone/src/App.jsx', 'export default function App() { return "standalone"; }\n');
    },
    env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }),
  },
  // #1062: a user-scope Codex install writes `~/.codex/hooks.json`, which
  // counts as coverage; a non-empty CODEX_HOME replaces that location.
  {
    id: 'context-codex-user-hook', verb: 'context', workspace: 'ctx-product-only',
    setup: (ws) => codexUserHook(ws, '.oracle-home/.codex'),
    env: env({ IMPECCABLE_PROVIDER_ID: 'codex', IMPECCABLE_NO_STALENESS_CHECK: '1' }),
  },
  {
    id: 'context-codex-home-hook', verb: 'context', workspace: 'ctx-product-only',
    setup: (ws) => codexUserHook(ws, 'codex-home'),
    env: env({ IMPECCABLE_PROVIDER_ID: 'agents', CODEX_HOME: `${WS}/codex-home`, IMPECCABLE_NO_STALENESS_CHECK: '1' }),
  },
  {
    id: 'context-codex-home-exclusive', verb: 'context', workspace: 'ctx-product-only',
    setup: (ws) => codexUserHook(ws, '.oracle-home/.codex'),
    env: env({ IMPECCABLE_PROVIDER_ID: 'codex', CODEX_HOME: `${WS}/codex-home`, IMPECCABLE_NO_STALENESS_CHECK: '1' }),
  },
  { id: 'context-legacy', verb: 'context', workspace: 'ctx-legacy', setup: legacySetup, env: env(), files: IMPECCABLE_FILES },
  { id: 'context-hook-disabled-env', verb: 'context', workspace: 'ctx-product-only', env: env({ IMPECCABLE_HOOK_DISABLED: 'yes' }), files: IMPECCABLE_FILES },
  {
    id: 'context-hook-disabled-config', verb: 'context', workspace: 'ctx-product-only',
    setup: (ws) => write(ws, '.impeccable/config.json', JSON.stringify({ hook: { enabled: false } }, null, 2) + '\n'),
    env: env(), files: IMPECCABLE_FILES,
  },
  { id: 'context-openai-key', verb: 'context', workspace: 'ctx-product-only', env: env({ OPENAI_API_KEY: 'sk-oracle' }), files: IMPECCABLE_FILES },
  // Boot directive budget cases: OPENAI_API_KEY, compact buildPath, and --command gating.
  { id: 'context-openai-key-with-build-path', verb: 'context', workspace: 'ctx-full', setup: (ws) => { sidecarNewer(ws); write(ws, '.impeccable/config.json', JSON.stringify({ buildPath: 'code' }) + '\n'); }, env: env({ OPENAI_API_KEY: 'sk-oracle-test' }), files: IMPECCABLE_FILES },
  { id: 'context-openai-key-no-product', verb: 'context', workspace: 'ctx-visual-only', env: env({ OPENAI_API_KEY: 'sk-oracle-test' }), files: IMPECCABLE_FILES },
  { id: 'context-command-polish', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--command', 'polish'], env: env({ OPENAI_API_KEY: 'sk-oracle-test' }), files: IMPECCABLE_FILES },
  { id: 'context-command-critique', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--command', 'critique'], env: env({ OPENAI_API_KEY: 'sk-oracle-test' }), files: IMPECCABLE_FILES },
  { id: 'context-command-overdrive', verb: 'context', workspace: 'ctx-full', setup: sidecarNewer, args: ['--command', 'overdrive'], env: env({ OPENAI_API_KEY: 'sk-oracle-test' }), files: IMPECCABLE_FILES },
  { id: 'context-no-staleness-check-env', verb: 'context', workspace: 'ctx-legacy', setup: legacySetup, env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  {
    id: 'context-no-staleness-check-config', verb: 'context', workspace: 'ctx-legacy',
    setup: (ws) => { legacySetup(ws); write(ws, '.impeccable/config.local.json', JSON.stringify({ stalenessCheck: false }, null, 2) + '\n'); },
    env: env(), files: IMPECCABLE_FILES,
  },
  {
    // Tier-1 throttling: the first boot reports mention/route findings, the
    // second boot within a week reports only `auto` ones. Both steps share
    // the isolated HOME, so the notice cache carries between them.
    id: 'context-staleness-throttle', verb: 'context', workspace: 'ctx-legacy', setup: legacySetup, env: env(), files: IMPECCABLE_FILES,
    steps: [{}, {}],
  },
  {
    id: 'context-staleness-cache-env', verb: 'context', workspace: 'ctx-legacy', setup: legacySetup,
    env: env({ IMPECCABLE_STALENESS_CACHE: `${WS}/.oracle-cache/notice.json` }), files: [...IMPECCABLE_FILES, '.oracle-cache/**'],
    steps: [{}, {}],
  },
  {
    id: 'context-dir-override', verb: 'context', workspace: 'ctx-empty',
    setup: (ws) => { write(ws, 'elsewhere/PRODUCT.md', '# Elsewhere\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\nweb\n\n## Positioning\nFound through IMPECCABLE_CONTEXT_DIR.\n'); write(ws, 'elsewhere/DESIGN.md', '# Design: Elsewhere\n\n## Colors\n- **Ink** (#111): Text.\n'); },
    env: env({ IMPECCABLE_CONTEXT_DIR: `${WS}/elsewhere` }), files: IMPECCABLE_FILES,
  },
  { id: 'context-dir-override-relative', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'ctx/PRODUCT.md', '# Rel\n\n<!-- impeccable:product-schema 1 -->\n\n## Positioning\nRelative override.\n'), env: env({ IMPECCABLE_CONTEXT_DIR: 'ctx' }), files: IMPECCABLE_FILES },
  { id: 'context-dir-override-ignored-when-project-has-product', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, 'elsewhere/PRODUCT.md', '# Should not load\n'), env: env({ IMPECCABLE_CONTEXT_DIR: `${WS}/elsewhere` }), files: IMPECCABLE_FILES },
  { id: 'context-dir-override-missing', verb: 'context', workspace: 'ctx-empty', env: env({ IMPECCABLE_CONTEXT_DIR: `${WS}/nowhere` }), files: IMPECCABLE_FILES },
  {
    id: 'context-build-path-local-over-shared', verb: 'context', workspace: 'ctx-full',
    setup: (ws) => { sidecarNewer(ws); write(ws, '.impeccable/config.local.json', JSON.stringify({ buildPath: 'code' }, null, 2) + '\n'); },
    env: env(), files: IMPECCABLE_FILES,
  },
  {
    id: 'context-build-path-invalid-ignored', verb: 'context', workspace: 'ctx-full',
    setup: (ws) => { sidecarNewer(ws); write(ws, '.impeccable/config.local.json', JSON.stringify({ buildPath: 'fast' }, null, 2) + '\n'); },
    env: env(), files: IMPECCABLE_FILES,
  },
  { id: 'context-fallback-dir-docs', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'docs/PRODUCT.md', '# Docs product\n\n<!-- impeccable:product-schema 1 -->\n\n## Positioning\nLives under docs/.\n'), env: env(), files: IMPECCABLE_FILES },
  // `product.md` is found through the case-insensitive lookup of PRODUCT.md on
  // macOS and Windows and reported under the canonical name; on a
  // case-sensitive file system the fallback scan finds it as `product.md`.
  // Both are right for their host, so the case runs only where the golden
  // was recorded.
  { id: 'context-lowercase-product-name', platforms: ['darwin', 'win32'], verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'product.md', '# lower\n\n<!-- impeccable:product-schema 1 -->\n\n## Positioning\nLowercase filename.\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-design-only', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'DESIGN.md', '---\nname: Only\n---\n# Design: Only\n\n## Colors\n- **Ink** (#111): Text.\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-seeded-world', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'DESIGN.md', '---\nname: "Seedbed Lobes"\nworld: "sd-seedbed-lobes"\ncolors:\n  ground: "#82cc5c"\n---\n# Design System: Seedbed Lobes\n\nReference image: https://impeccable.style/worlds/cards/sd-seedbed-lobes.webp\n'), env: env(), files: IMPECCABLE_FILES },
  // A seeded world outranks a scaffold's starter CSS: SEEDED_WORLD still fires
  // when that CSS reads as a visual implementation, and the no-PRODUCT.md boot
  // never calls the starter CSS the incumbent authority.
  { id: 'context-seeded-world-starter-css', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'DESIGN.md', '---\nname: "Seedbed Lobes"\nworld: "sd-seedbed-lobes"\ncolors:\n  ground: "#82cc5c"\n---\n# Design System: Seedbed Lobes\n\nReference image: https://impeccable.style/worlds/cards/sd-seedbed-lobes.webp\n'); write(ws, 'app/globals.css', ':root {\n  --background: #ffffff;\n  --foreground: #171717;\n  --font-mono: ui-monospace;\n}\n\nbody {\n  color: var(--foreground);\n  background: var(--background);\n}\n'); }, env: env(), files: IMPECCABLE_FILES },
  { id: 'context-seeded-world-starter-css-with-product', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => { write(ws, 'DESIGN.md', '---\nname: "Seedbed Lobes"\nworld: "sd-seedbed-lobes"\n---\n# Design System: Seedbed Lobes\n\nReference image: https://impeccable.style/worlds/cards/sd-seedbed-lobes.webp\n'); write(ws, 'app/globals.css', ':root {\n  --background: #ffffff;\n  --foreground: #171717;\n  --font-mono: ui-monospace;\n}\n'); }, env: env(), files: IMPECCABLE_FILES },
  // `impeccable world` refuses on any DESIGN.md the context reader would read,
  // not just a root one, and names it; no request is made, so this runs offline.
  { id: 'world-refuses-docs-design', verb: 'world', workspace: 'ctx-empty', setup: (ws) => write(ws, 'docs/DESIGN.md', '# Ours\n'), args: ['kinpaku'], env: env({ IMPECCABLE_CREDENTIAL_STORE: 'file' }), files: [...IMPECCABLE_FILES, 'docs/**'] },
  { id: 'context-empty-platform-section', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'PRODUCT.md', '# P\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\n## Positioning\nEmpty platform section.\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-android', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'PRODUCT.md', '# P\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\nAndroid\n\n## Positioning\nNative android.\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-adaptive-word', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'PRODUCT.md', '# P\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\nadaptive\n\n## Positioning\nAdaptive keyword.\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-native-evidence-web', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, 'ios/Podfile', "platform :ios, '15.0'\n"), env: env(), files: IMPECCABLE_FILES },
  // With no `## Platform`, an iOS Xcode project or an Android app manifest sets the platform;
  // only an explicit `web` is contradicted (and asked about).
  { id: 'context-native-inferred-xcode', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'Habits.xcodeproj/project.pbxproj', '// pbx\nSDKROOT = iphoneos;\n'); write(ws, 'Habits/ContentView.swift', 'import SwiftUI\n\nstruct ContentView: View {\n    var body: some View { Text("Habits") }\n}\n'); }, env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-inferred-android', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'app/src/main/AndroidManifest.xml', '<manifest>\n  <application>\n    <activity android:name=".MainActivity" />\n  </application>\n</manifest>\n'), env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-multiplatform-nested', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'ios-app/Shows/Shows.xcodeproj/project.pbxproj', '// pbx\nIPHONEOS_DEPLOYMENT_TARGET = 17.4;\n'); write(ws, 'android-app/app/src/main/AndroidManifest.xml', '<manifest><application><activity android:name=".MainActivity" /></application></manifest>\n'); }, env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-xcodegen', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'project.yml', 'name: Chat\noptions:\n  deploymentTarget:\n    iOS: \'18.0\'\n'); write(ws, 'Chat/ChatApp.swift', 'import SwiftUI\n'); }, env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-named-app-module', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'app-mail/src/main/AndroidManifest.xml', '<manifest><application><activity android:name=".MainActivity" /></application></manifest>\n'), env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-capacitor-stays-web', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'package.json', JSON.stringify({ name: 'app', private: true, dependencies: { react: '19.0.0', '@capacitor/core': '7.0.0', '@capacitor/android': '7.0.0' } }, null, 2) + '\n'); write(ws, 'android/build.gradle', '// capacitor\n'); write(ws, 'android/app/src/main/AndroidManifest.xml', '<manifest><application><activity android:name=".MainActivity" /></application></manifest>\n'); }, env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-dart-package-stays-web', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'pubspec.yaml', 'name: parser\nenvironment:\n  sdk: ^3.5.0\n'); write(ws, 'lib/parser.dart', 'int parse(String s) => int.parse(s);\n'); }, env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-macos-xcode-stays-web', verb: 'context', workspace: 'ctx-empty', setup: (ws) => write(ws, 'Tool.xcodeproj/project.pbxproj', '// pbx\nSDKROOT = macosx;\n'), env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-declared-web-xcode', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'PRODUCT.md', '# P\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\nweb\n\n## Positioning\nWeb first.\n'); write(ws, 'Habits.xcodeproj/project.pbxproj', '// pbx\nSDKROOT = iphoneos;\n'); }, env: env(), files: IMPECCABLE_FILES },
  // #1644: a native `## Platform` does not steer a web `--target`; a React Native one still gets it.
  { id: 'context-native-web-target', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'PRODUCT.md', '# Product\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\nios\n\n## Users\nPeople who track habits.\n'); write(ws, 'src/index.html', '<!doctype html>\n<title>Site</title>\n<h1>Habits</h1>\n'); }, args: ['--target', 'src/index.html'], env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-native-rn-target', verb: 'context', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'PRODUCT.md', '# Product\n\n<!-- impeccable:product-schema 1 -->\n\n## Platform\n\nios\n\n## Users\nPeople who track habits.\n'); write(ws, 'package.json', JSON.stringify({ name: 'app', private: true, dependencies: { 'react-native': '0.74.0' } }, null, 2) + '\n'); write(ws, 'src/App.tsx', 'export default function App() { return null; }\n'); }, args: ['--target', 'src/App.tsx'], env: env({ IMPECCABLE_NO_STALENESS_CHECK: '1' }), files: IMPECCABLE_FILES },
  { id: 'context-build-path-unset-with-surfaces', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.impeccable/surfaces/src-app-tsx.md', '---\nversion: 1\nslug: "src-app-tsx"\nprimary_target: "src/App.tsx"\nrelated_targets: []\n---\n\n# Surface brief: App\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-project-roots-match-nothing', verb: 'context', workspace: 'ctx-monorepo', setup: (ws) => write(ws, '.impeccable/config.json', JSON.stringify({ projectRoots: ['services/*'] }, null, 2) + '\n'), env: env(), files: IMPECCABLE_FILES },
  // #1014: target selection offers only workspaces with a UI signal and counts
  // the rest; explicit projectRoots are never filtered; a `!` projectRoots
  // entry still hides a workspace; no UI workspace at all keeps the full list.
  { id: 'context-monorepo-tooling-root', verb: 'context', workspace: 'ctx-monorepo-tooling', env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-tooling-explicit-roots', verb: 'context', workspace: 'ctx-monorepo-tooling', setup: (ws) => write(ws, '.impeccable/config.json', JSON.stringify({ projectRoots: ['apps/*', 'packages/scripts'] }, null, 2) + '\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-tooling-negated-root', verb: 'context', workspace: 'ctx-monorepo-tooling', setup: (ws) => write(ws, '.impeccable/config.json', JSON.stringify({ projectRoots: ['!packages/ui'] }, null, 2) + '\n'), env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-tooling-no-ui', verb: 'context', workspace: 'ctx-monorepo-tooling', setup: (ws) => { fs.rmSync(path.join(ws, 'apps/web'), { recursive: true }); fs.rmSync(path.join(ws, 'packages/ui'), { recursive: true }); fs.rmSync(path.join(ws, 'apps/mobile'), { recursive: true }); }, env: env(), files: IMPECCABLE_FILES },
  { id: 'context-monorepo-tooling-bare-name', verb: 'context', workspace: 'ctx-monorepo-tooling', args: ['--target', 'tsconfig'], env: env(), files: IMPECCABLE_FILES },
  { id: 'context-hook-manifest-source-provider', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.claude/settings.local.json', JSON.stringify({ hooks: { PostToolUse: [{ hooks: [{ type: 'command', command: 'node .claude/skills/impeccable/scripts/hook.mjs' }] }] } }, null, 2) + '\n'), env: env(), files: IMPECCABLE_FILES },
  // Upgrade path (triage E8): a v3 install left a `.claude/settings.local.json`
  // naming the retired `node .../hook.mjs` script. Under the real provider the
  // stale marker must NOT count as an active hook, so MANUAL_DETECTOR_REQUIRED
  // still fires (the launcher-era script no longer exists; the hook is dead).
  { id: 'context-stale-hook-manifest', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.claude/settings.local.json', JSON.stringify({ hooks: { PostToolUse: [{ matcher: 'Edit', hooks: [{ type: 'command', command: 'node "${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/hook.mjs"' }] }] } }, null, 2) + '\n'), env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }), files: IMPECCABLE_FILES },
  // Control: the launcher-era manifest still counts as an active hook, so
  // MANUAL_DETECTOR_REQUIRED is suppressed exactly as before.
  { id: 'context-launcher-hook-active', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.claude/settings.local.json', JSON.stringify({ hooks: { PostToolUse: [{ matcher: 'Edit', hooks: [{ type: 'command', command: '[ ! -f "${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable" ] || "${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/impeccable" hook' }] }] } }, null, 2) + '\n'), env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }), files: IMPECCABLE_FILES },
  // A harness with a hook surface and no manifest in reach: CONTEXT_STALE
  // carries `hook-not-installed` and the fixed doctor sentence, spelled with
  // the provider's command prefix. The fix names `hooks on` because a project
  // skill folder is there for it to install beside; without one it names
  // `update` (doctor-hook-not-installed-json).
  { id: 'context-hook-not-installed', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.claude/skills/impeccable/SKILL.md', ''), env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }), files: IMPECCABLE_FILES },
  { id: 'context-hook-not-installed-codex', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.agents/skills/impeccable/SKILL.md', ''), env: env({ IMPECCABLE_PROVIDER_ID: 'codex' }), files: IMPECCABLE_FILES },
  // A declined install prompt keeps it quiet (`hooks off` writes
  // `hook.enabled: false`, covered by context-hook-at-enclosing-git-root-disabled).
  { id: 'context-hook-not-installed-declined', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.impeccable/config.local.json', JSON.stringify({ hook: { consent: 'declined' } }) + '\n'), env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }), files: IMPECCABLE_FILES },
  // A plugin install resolves to the `source` provider, which has no hook
  // surface: the plugin ships its own hooks, so there is nothing to install
  // and no finding.
  { id: 'context-hook-not-installed-plugin', verb: 'context', workspace: 'ctx-product-only', env: env({ IMPECCABLE_SKILL_DIR: '<REPO>/plugin/skills/impeccable' }), files: IMPECCABLE_FILES },
  // A plugin or app-bundled hook leaves no manifest, only its sessions in
  // `.impeccable/hook.cache.json`. One updated this week counts as installed:
  // no `hook-not-installed`, no MANUAL_DETECTOR_REQUIRED (#1392). An older one
  // does not. No `files`: the cache carries the setup's clock.
  { id: 'context-hook-recent-cache-codex', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.agents/skills/impeccable/SKILL.md', ''); hookCache(ws, Date.now()); }, env: env({ IMPECCABLE_PROVIDER_ID: 'codex' }) },
  { id: 'context-hook-expired-cache-codex', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.agents/skills/impeccable/SKILL.md', ''); hookCache(ws, Date.now() - 8 * 24 * 60 * 60 * 1000); }, env: env({ IMPECCABLE_PROVIDER_ID: 'codex' }) },
  { id: 'context-hook-recent-cache-plugin', verb: 'context', workspace: 'ctx-product-only', setup: (ws) => hookCache(ws, Date.now()), env: env({ IMPECCABLE_SKILL_DIR: '<REPO>/plugin/skills/impeccable' }) },

  // ======================================================================
  // doctor
  // ======================================================================
  { id: 'doctor-help', verb: 'doctor', workspace: 'ctx-empty', args: ['--help'], env: env() },
  { id: 'doctor-help-short', verb: 'doctor', workspace: 'ctx-empty', args: ['-h', '--json'], env: env() },
  { id: 'doctor-empty-text', verb: 'doctor', workspace: 'ctx-empty', env: env() },
  { id: 'doctor-empty-json', verb: 'doctor', workspace: 'ctx-empty', args: ['--json'], env: env() },
  { id: 'doctor-visual-only-text', verb: 'doctor', workspace: 'ctx-visual-only', env: env() },
  { id: 'doctor-visual-only-json', verb: 'doctor', workspace: 'ctx-visual-only', args: ['--json'], env: env() },
  { id: 'doctor-product-only-text', verb: 'doctor', workspace: 'ctx-product-only', env: env() },
  { id: 'doctor-product-only-json', verb: 'doctor', workspace: 'ctx-product-only', args: ['--json'], env: env() },
  { id: 'doctor-full-text', verb: 'doctor', workspace: 'ctx-full', setup: sidecarNewer, env: env() },
  { id: 'doctor-full-json', verb: 'doctor', workspace: 'ctx-full', setup: sidecarNewer, args: ['--json'], env: env() },
  // Boot and deep findings keep their established artifact order (the JS
  // shared the boot policy with doctor in 80997663).
  {
    id: 'doctor-order-boot-and-deep', verb: 'doctor', workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, 'PRODUCT.md', '# Product\n\n## Register\n\nbrand\n\n## Users\nDesigners.\n');
      write(ws, 'DESIGN.md', '---\nname: Example\n---\n\n# Design System: Example\n');
      write(ws, '.impeccable/design.json', JSON.stringify({ schemaVersion: 1 }));
      write(ws, '.impeccable/config.json', JSON.stringify({ unknownSetting: true }));
    },
    args: ['--json'], env: env(),
  },
  { id: 'doctor-full-sidecar-stale', verb: 'doctor', workspace: 'ctx-full', setup: (ws) => { touch(path.join(ws, 'DESIGN.md'), T_NEW); touch(path.join(ws, '.impeccable/design.json'), T_OLD); }, args: ['--json'], env: env() },
  { id: 'doctor-native-ios-text', verb: 'doctor', workspace: 'ctx-native-ios', env: env() },
  { id: 'doctor-native-ios-json', verb: 'doctor', workspace: 'ctx-native-ios', args: ['--json'], env: env() },
  { id: 'doctor-adaptive-text', verb: 'doctor', workspace: 'ctx-adaptive', env: env() },
  { id: 'doctor-adaptive-json', verb: 'doctor', workspace: 'ctx-adaptive', args: ['--json'], env: env() },
  { id: 'doctor-bad-platform-text', verb: 'doctor', workspace: 'ctx-bad-platform', env: env() },
  { id: 'doctor-bad-platform-json', verb: 'doctor', workspace: 'ctx-bad-platform', args: ['--json'], env: env() },
  { id: 'doctor-monorepo-text', verb: 'doctor', workspace: 'ctx-monorepo', env: env() },
  { id: 'doctor-monorepo-json', verb: 'doctor', workspace: 'ctx-monorepo', args: ['--json'], env: env() },
  { id: 'doctor-monorepo-target-a', verb: 'doctor', workspace: 'ctx-monorepo', args: ['--json', '--target', 'apps/a'], env: env() },
  { id: 'doctor-monorepo-target-b', verb: 'doctor', workspace: 'ctx-monorepo', args: ['--target', 'apps/b/src/App.tsx'], env: env() },
  { id: 'doctor-monorepo-child-cwd', verb: 'doctor', workspace: 'ctx-monorepo', cwd: 'apps/a', args: ['--json'], env: env() },
  { id: 'doctor-monorepo-roots-match-nothing', verb: 'doctor', workspace: 'ctx-monorepo', setup: (ws) => write(ws, '.impeccable/config.json', JSON.stringify({ projectRoots: ['services/*'] }, null, 2) + '\n'), env: env() },
  { id: 'doctor-legacy-text', verb: 'doctor', workspace: 'ctx-legacy', setup: legacySetup, env: env(), files: IMPECCABLE_FILES },
  { id: 'doctor-legacy-json', verb: 'doctor', workspace: 'ctx-legacy', setup: legacySetup, args: ['--json'], env: env(), files: IMPECCABLE_FILES },
  // A Cursor manifest still on the retired preToolUse gate is an `auto`
  // finding; --fix moves the entry to postToolUse in place.
  { id: 'doctor-cursor-gate-json', verb: 'doctor', workspace: 'ctx-product-only', setup: cursorGateSetup, args: ['--json'], env: env({ IMPECCABLE_PROVIDER_ID: 'cursor' }), files: ['.cursor/hooks.json'] },
  { id: 'doctor-cursor-gate-fix', verb: 'doctor', workspace: 'ctx-product-only', setup: cursorGateSetup, args: ['--fix'], env: env({ IMPECCABLE_PROVIDER_ID: 'cursor' }), files: ['.cursor/hooks.json'] },
  { id: 'doctor-legacy-fix', verb: 'doctor', workspace: 'ctx-legacy', setup: legacySetup, args: ['--fix'], env: env(), files: IMPECCABLE_FILES },
  { id: 'doctor-legacy-fix-json', verb: 'doctor', workspace: 'ctx-legacy', setup: legacySetup, args: ['--fix', '--json'], env: env(), files: IMPECCABLE_FILES },
  { id: 'doctor-legacy-fix-twice', verb: 'doctor', workspace: 'ctx-legacy', setup: legacySetup, args: ['--fix'], env: env(), files: IMPECCABLE_FILES, steps: [{}, {}, { args: ['--json'] }] },
  {
    id: 'doctor-legacy-fix-no-overwrite', verb: 'doctor', workspace: 'ctx-legacy',
    setup: (ws) => { legacySetup(ws); write(ws, '.impeccable/design.json', JSON.stringify({ schemaVersion: 2 }) + '\n'); },
    args: ['--fix'], env: env(), files: IMPECCABLE_FILES,
  },
  {
    // Unstamped PRODUCT.md that already has a v4 section: --fix stamps it.
    id: 'doctor-fix-stamps-product', verb: 'doctor', workspace: 'ctx-product-only',
    setup: (ws) => write(ws, 'PRODUCT.md', '# Unstamped\n\n## Platform\n\nweb\n\n## Positioning\nHas a v4 section but no stamp.\n'),
    args: ['--fix'], env: env(), files: IMPECCABLE_FILES, steps: [{}, {}],
  },
  { id: 'doctor-fix-clean', verb: 'doctor', workspace: 'ctx-full', setup: sidecarNewer, args: ['--fix'], env: env(), files: IMPECCABLE_FILES },
  { id: 'doctor-target-missing-value', verb: 'doctor', workspace: 'ctx-full', setup: sidecarNewer, args: ['--json', '--target'], env: env() },
  { id: 'doctor-target-eq-empty', verb: 'doctor', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target='], env: env() },
  { id: 'doctor-target-file', verb: 'doctor', workspace: 'ctx-full', setup: sidecarNewer, args: ['--target=src/pages/index.astro'], env: env() },
  { id: 'doctor-hook-conflict', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/config.json', JSON.stringify({ hook: { enabled: false } }, null, 2) + '\n'); write(ws, '.claude/settings.local.json', JSON.stringify({ hooks: { PostToolUse: [{ hooks: [{ type: 'command', command: 'node .claude/skills/impeccable/scripts/hook.mjs' }] }] } }, null, 2) + '\n'); }, args: ['--json'], env: env() },
  { id: 'doctor-legacy-live-dir', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.impeccable-live/sessions/s1.json', '{}\n'), args: ['--fix'], env: env() },
  { id: 'doctor-spent-build-artifacts', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/build/state.json', JSON.stringify({ comp: '.impeccable/mocks/comp-1.png', finish: { disposition: 'ship', spent: ['.impeccable/mocks/comp-2.png', '.impeccable/mocks/comp-3.png'] } }) + '\n'); write(ws, '.impeccable/mocks/comp-1.png', 'x'); write(ws, '.impeccable/mocks/comp-2.png', 'x'); }, args: ['--json'], env: env() },
  { id: 'doctor-design-seed-marker', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => write(ws, 'DESIGN.md', "<!-- SEED: established with the user before implementation; re-run /impeccable document once there's code to capture the actual tokens and components. -->\n# Seed\n\n## Colors\n- **Ink** (#111): Text.\n\n## Typography\n**Body Font:** Inter\n"), args: ['--json'], env: env() },
  { id: 'doctor-design-coverage-missing-all', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => write(ws, 'DESIGN.md', '# Thin\n\nNo canonical sections at all.\n'), env: env() },
  { id: 'doctor-sidecar-schema-missing', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => { write(ws, 'DESIGN.md', '# D\n\n## Colors\n- x\n\n## Typography\n- y\n\n## Components\n- z\n'); write(ws, '.impeccable/design.json', '{"title":"x"}\n'); sidecarNewer(ws); }, args: ['--json'], env: env() },
  { id: 'doctor-config-local-and-shared', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/config.json', '{"buildPath":"comp","detector":{"ignoreRules":["*","GRADIENT-TEXT"]}}\n'); write(ws, '.impeccable/config.local.json', '{"buildPath":"maybe","nope":1}\n'); }, env: env() },
  { id: 'doctor-config-malformed', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.impeccable/config.json', '{not json'), env: env() },
  { id: 'doctor-config-array', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.impeccable/config.json', '[1,2]\n'), env: env() },
  { id: 'doctor-hook-script-missing', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.claude/settings.json', JSON.stringify({ hooks: { Stop: [{ hooks: [{ type: 'command', command: 'node "${CLAUDE_PROJECT_DIR}/.claude/skills/impeccable/scripts/hook.mjs"' }] }] } }, null, 2) + '\n'), args: ['--json'], env: env() },
  { id: 'doctor-codex-user-hook-script-missing', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => codexUserHook(ws, '.oracle-home/.codex'), args: ['--json'], env: env({ IMPECCABLE_PROVIDER_ID: 'codex' }) },
  { id: 'doctor-codex-home-hook-script-missing', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => codexUserHook(ws, 'codex-home'), args: ['--json'], env: env({ IMPECCABLE_PROVIDER_ID: 'codex', CODEX_HOME: `${WS}/codex-home` }) },
  { id: 'doctor-hook-script-present', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.claude/settings.json', JSON.stringify({ hooks: { Stop: [{ hooks: [{ type: 'command', command: 'node .claude/skills/impeccable/scripts/hook.mjs' }] }] } }, null, 2) + '\n'); write(ws, '.claude/skills/impeccable/scripts/hook.mjs', '// present\n'); }, args: ['--json'], env: env() },
  { id: 'doctor-hook-not-installed-text', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => write(ws, '.claude/skills/impeccable/SKILL.md', ''), env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }) },
  // The skill folder sits above cwd: `hooks on` only installs beside a skill
  // folder in the directory it runs in, so the fix names that directory.
  { id: 'doctor-hook-not-installed-skill-above-cwd', verb: 'doctor', workspace: 'ctx-product-only', cwd: 'web', setup: (ws) => { gitBoundary(ws, '.'); write(ws, '.claude/skills/impeccable/SKILL.md', ''); write(ws, 'web/package.json', JSON.stringify({ name: 'web' }) + '\n'); }, args: ['--json'], env: env({ IMPECCABLE_PROVIDER_ID: 'claude-code' }) },
  { id: 'doctor-hook-not-installed-json', verb: 'doctor', workspace: 'ctx-product-only', args: ['--json'], env: env({ IMPECCABLE_PROVIDER_ID: 'cursor' }) },
  { id: 'doctor-hook-recent-cache-json', verb: 'doctor', workspace: 'ctx-product-only', setup: (ws) => hookCache(ws, Date.now()), args: ['--json'], env: env({ IMPECCABLE_PROVIDER_ID: 'cursor' }) },
  {
    // What DESIGN.md contradicts (REN-2129): a component it names that is gone, a colour its token file lost.
    id: 'doctor-design-drift', verb: 'doctor', workspace: 'ctx-signals',
    setup: (ws) => {
      write(ws, 'styles/tokens.css', ':root { --brand: #c8552b; }\n');
      write(ws, 'DESIGN.md', '---\ncolors:\n  brand: "#c8552b"\n  gold: "#d4af37"\n---\n# D\n\nTokens: `styles/tokens.css`. Cards: `src/Card.tsx`.\n\n## Colors\n- x\n\n## Typography\n- y\n\n## Components\n- z\n');
    },
    args: ['--json'], env: env(),
  },
  {
    // Package names, Tailwind utilities, file-name patterns and formats are not files (issue 1674); a missing file still is.
    id: 'doctor-design-dead-path-names', verb: 'doctor', workspace: 'ctx-signals',
    setup: (ws) => write(ws, 'DESIGN.md', '# D\n\nIcons: `@phosphor-icons/react`, `motion/react`. Overlay `white/70`, `hover:bg-bg-sunken/50`, `ring-ring/65`. Covers: `public/covers/{type}-{subject}.svg`. Counter: `current/max`, `412/50,000`. Cards: `src/Card.tsx`.\n'),
    args: ['--json'], env: env(),
  },
  // `design-compact` (REN-2129, S3): proposes a long DESIGN.md as its map and writes only with --write, never over an
  // archive that exists. The long fixture's frontmatter carries a comment, a quoted hex and a rule the map keeps.
  ...(() => {
    const LONG = '---\nname: Oracle\n# All values mirror tokens.css.\ncolors:\n  brand: "#c8552b"   # the accent\n  ink: "oklch(14% 0 0)"\n---\n\n# Oracle Design\n\n**The One Accent Rule.** Brand stays under 10% of any screen.\n\n## Don\'ts\n\n- Don\'t add drop shadows to cards.\n\n' + 'A long paragraph of history that a map leaves in the original.\n\n'.repeat(40);
    const long = (ws) => write(ws, 'DESIGN.md', LONG);
    const files = ['DESIGN.md', '.impeccable/design-full.md'];
    return [
      { id: 'design-compact-short', verb: 'design-compact', workspace: 'ctx-signals', setup: (ws) => write(ws, 'DESIGN.md', '# D\n\nShort.\n'), env: env(), files },
      { id: 'design-compact-propose', verb: 'design-compact', workspace: 'ctx-signals', setup: long, env: env(), files },
      { id: 'design-compact-write', verb: 'design-compact', workspace: 'ctx-signals', setup: long, args: ['--write'], env: env(), files },
      // A planted link where the archive goes is never followed: refused, nothing written through it.
      { id: 'design-compact-write-archive-link', verb: 'design-compact', workspace: 'ctx-signals', setup: (ws) => { long(ws); fs.mkdirSync(`${ws}/.impeccable`, { recursive: true }); fs.symlinkSync(`${ws}/elsewhere.md`, `${ws}/.impeccable/design-full.md`); }, args: ['--write'], env: env(), files: ['DESIGN.md', 'elsewhere.md'] },
      // A DESIGN.md design-compact wrote is carried as written, even past the map budget: never a map of a map.
      { id: 'context-compacted-design', verb: 'context', workspace: 'ctx-signals', setup: (ws) => write(ws, 'DESIGN.md', '---\nname: Oracle\ncolors:\n' + Array.from({ length: 60 }, (_, i) => `  tone-${i}: "oklch(${i}% 0.01 95)"\n`).join('') + '---\n\n# Oracle Design\n\n<!-- impeccable:design-map -->\nRules:\n- The One Accent Rule. Brand stays under 10% of any screen.\nMap: src/tokens.css\nFull: .impeccable/design-full.md (read a section when you need its detail)\n'), env: env() },
      ...[false, true].flatMap((archived) => {
        const setup = (ws) => {
          write(ws, 'DESIGN.md', '---\nname: Oracle\ncolors:\n' + Array.from({ length: 60 }, (_, i) => `  tone-${i}: "oklch(${i}% 0.01 95)"\n`).join('') + '---\n\n# Oracle Design\n\n<!-- impeccable:design-map -->\nFull: .impeccable/design-full.md (read a section when you need its detail)\n');
          if (archived) write(ws, '.impeccable/design-full.md', LONG);
        };
        return (archived ? [true] : [true, false]).map((json) => ({
          id: `doctor-compacted-design-${archived ? 'archive' : 'missing'}-${json ? 'json' : 'text'}`,
          verb: 'doctor', workspace: 'ctx-signals', setup, args: json ? ['--json'] : [], env: env(),
        }));
      }),
      { id: 'design-compact-write-archive-exists', verb: 'design-compact', workspace: 'ctx-signals', setup: (ws) => { long(ws); write(ws, '.impeccable/design-full.md', 'An earlier original.\n'); }, args: ['--write'], env: env(), files },
    ];
  })(),
  // `design-lookup` (REN-2129, S4): one token, component or section on demand, each with its file, instead of a whole
  // file read; a term that finds nothing says where it looked and which named token files are gone.
  ...(() => {
    const DESIGN = '---\nname: Oracle\ncolors:\n  brand: "#c8552b"\n---\n\n# Oracle Design\n\nTokens: `styles/tokens.css`, `styles/gone.css`.\n\n## Elevation\n\nCards rest on borders.\n\n## Typography\n\nOne family.\n';
    const setup = (ws) => {
      write(ws, 'DESIGN.md', DESIGN);
      write(ws, 'styles/tokens.css', ':root {\n  --brand: #c8552b;\n  --cap-lift:\n    inset 0 1px 0 white,\n    0 2px 3px black;\n}\n');
      write(ws, '.impeccable/design.json', JSON.stringify({ extensions: { shadows: [{ name: 'CTA Lift', value: '0 18px 48px black', purpose: 'Hover lift.' }] } }));
    };
    return [
      { id: 'design-lookup-token', verb: 'design-lookup', workspace: 'ctx-signals', setup, args: ['lift'], env: env() },
      { id: 'design-lookup-value-and-section', verb: 'design-lookup', workspace: 'ctx-signals', setup, args: ['#C8552B', 'elevation'], env: env() },
      { id: 'design-lookup-nothing', verb: 'design-lookup', workspace: 'ctx-signals', setup, args: ['patina'], env: env() },
      { id: 'design-lookup-no-term', verb: 'design-lookup', workspace: 'ctx-signals', setup, env: env() },
    ];
  })(),
  // `font-fetch` (REN-1952): its refusals, all before any network call. A linked fonts directory never takes a write.
  { id: 'font-fetch-help', verb: 'font-fetch', workspace: 'ctx-empty', args: ['--help'], env: env() },
  { id: 'font-fetch-no-family', verb: 'font-fetch', workspace: 'ctx-empty', env: env() },
  { id: 'font-fetch-bad-weights', verb: 'font-fetch', workspace: 'ctx-empty', args: ['Inter', '--weights', 'bold'], env: env() },
  { id: 'font-fetch-out-escapes', verb: 'font-fetch', workspace: 'ctx-empty', args: ['Inter', '--out', '../fonts'], env: env() },
  {
    id: 'font-fetch-out-linked', verb: 'font-fetch', workspace: 'ctx-empty',
    setup: (ws) => { fs.mkdirSync(`${ws}/assets`, { recursive: true }); fs.symlinkSync('/tmp', `${ws}/assets/fonts`); },
    args: ['Inter'], env: env(),
  },
  { id: 'doctor-design-no-drift', verb: 'doctor', workspace: 'ctx-signals', setup: (ws) => { write(ws, 'DESIGN.md', '# D\n\n## Colors\n- x\n\n## Typography\n- y\n\n## Components\n- z\n'); gitInit(ws); }, args: ['--json'], env: env() },

  // ======================================================================
  // pin
  // ======================================================================
  { id: 'pin-usage-no-args', verb: 'pin', workspace: 'ctx-pin', env: env() },
  { id: 'pin-usage-one-arg', verb: 'pin', workspace: 'ctx-pin', args: ['pin'], env: env() },
  { id: 'pin-help', verb: 'pin', workspace: 'ctx-pin', args: ['--help'], env: env(), files: ['.*/skills/**'] },
  { id: 'pin-bad-action', verb: 'pin', workspace: 'ctx-pin', args: ['toggle', 'audit'], env: env() },
  { id: 'pin-bad-command', verb: 'pin', workspace: 'ctx-pin', args: ['pin', 'doctor'], env: env() },
  { id: 'pin-bad-command-teach', verb: 'pin', workspace: 'ctx-pin', args: ['pin', 'teach'], env: env() },
  { id: 'pin-no-harness', verb: 'pin', workspace: 'ctx-empty', args: ['pin', 'audit'], env: env(), files: ['.*/skills/**'] },
  { id: 'pin-unpin-no-harness', verb: 'pin', workspace: 'ctx-empty', args: ['unpin', 'audit'], env: env(), files: ['.*/skills/**'] },
  { id: 'pin-polish', verb: 'pin', workspace: 'ctx-pin', args: ['pin', 'polish'], env: env(), files: ['.*/skills/**'] },
  { id: 'pin-audit-skips-existing', verb: 'pin', workspace: 'ctx-pin', args: ['pin', 'audit'], env: env(), files: ['.*/skills/**'] },
  { id: 'pin-live-from-subdir', verb: 'pin', workspace: 'ctx-pin', cwd: 'sub/deeper', setup: (ws) => fs.mkdirSync(path.join(ws, 'sub/deeper'), { recursive: true }), args: ['pin', 'live'], env: env(), files: ['.*/skills/**'] },
  // #1696: a .git and package.json in the home dir are not a project, so a
  // pin from a marker-less folder below home never writes into home's harness.
  {
    id: 'pin-git-home-not-project-root', verb: 'pin', workspace: 'ctx-empty', cwd: 'proj/sub',
    setup: (ws) => { fs.mkdirSync(path.join(ws, '.git')); fs.mkdirSync(path.join(ws, 'proj/sub'), { recursive: true }); write(ws, '.claude/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n'); },
    args: ['pin', 'polish'], env: env({ HOME: WS, USERPROFILE: WS }), files: ['.*/skills/**'],
  },
  { id: 'pin-unpin-nothing-pinned', verb: 'pin', workspace: 'ctx-pin', args: ['unpin', 'polish'], env: env(), files: ['.*/skills/**'] },
  { id: 'pin-unpin-skips-non-pinned', verb: 'pin', workspace: 'ctx-pin', args: ['unpin', 'audit'], env: env(), files: ['.*/skills/**'] },
  { id: 'pin-then-unpin', verb: 'pin', workspace: 'ctx-pin', env: env(), files: ['.*/skills/**'], steps: [{ args: ['pin', 'critique'] }, { args: ['pin', 'critique'] }, { args: ['unpin', 'critique'] }, { args: ['unpin', 'critique'] }] },
  { id: 'pin-i-impeccable-alias', verb: 'pin', workspace: 'ctx-empty', setup: (ws) => write(ws, '.codex/skills/i-impeccable/SKILL.md', '---\nname: i-impeccable\n---\n'), args: ['pin', 'shape'], env: env(), files: ['.*/skills/**'] },
  // #483: OpenCode does not surface a pinned SKILL.md in its slash menu, so a
  // pin there writes `commands/impeccable-<cmd>.md` instead, in the project
  // scope and in the user config dir, and never a `.opencode/skills/<cmd>`.
  {
    id: 'pin-opencode-project', verb: 'pin', workspace: 'ctx-empty',
    setup: (ws) => write(ws, '.opencode/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n'),
    args: ['pin', 'polish'], env: env(), files: ['.*/skills/**', '.*/commands/**'],
  },
  {
    id: 'pin-opencode-user-scope', verb: 'pin', workspace: 'ctx-empty',
    args: ['pin', 'polish'],
    env: env({ OPENCODE_CONFIG_DIR: `${WS}/oc-config` }),
    setup: (ws) => write(ws, 'oc-config/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n'),
    files: ['oc-config/**'],
  },
  {
    id: 'pin-opencode-skips-foreign-command', verb: 'pin', workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, '.opencode/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n');
      write(ws, '.opencode/commands/impeccable-polish.md', '---\ndescription: hand written\n---\n');
    },
    args: ['pin', 'polish'], env: env(), files: ['.*/skills/**', '.*/commands/**'],
  },
  {
    id: 'pin-opencode-then-unpin', verb: 'pin', workspace: 'ctx-empty',
    setup: (ws) => write(ws, '.opencode/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n'),
    env: env(), files: ['.*/skills/**', '.*/commands/**'],
    steps: [{ args: ['pin', 'polish'] }, { args: ['unpin', 'polish'] }, { args: ['unpin', 'polish'] }],
  },
  {
    id: 'pin-opencode-unpin-skips-foreign', verb: 'pin', workspace: 'ctx-empty',
    setup: (ws) => write(ws, '.opencode/commands/impeccable-polish.md', '---\ndescription: hand written\n---\n'),
    args: ['unpin', 'polish'], env: env(), files: ['.*/skills/**', '.*/commands/**'],
  },
  { id: 'pin-list-empty', verb: 'pin', workspace: 'ctx-empty', args: ['list'], env: env() },
  {
    id: 'pin-list-after-pin', verb: 'pin', workspace: 'ctx-pin', env: env(), files: ['.*/skills/**'],
    steps: [{ args: ['pin', 'polish'] }, { args: ['list'] }],
  },
  {
    id: 'pin-list-filter-audit', verb: 'pin', workspace: 'ctx-empty', env: env(), files: ['.*/skills/**'],
    setup: (ws) => {
      write(ws, '.claude/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n');
      write(ws, '.cursor/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n');
    },
    steps: [{ args: ['pin', 'audit'] }, { args: ['pin', 'polish'] }, { args: ['list', 'audit'] }],
  },
  {
    id: 'pin-list-json', verb: 'pin', workspace: 'ctx-pin', env: env(), files: ['.*/skills/**'],
    steps: [{ args: ['pin', 'polish'] }, { args: ['list', '--json'] }],
  },
  {
    id: 'pin-list-opencode-project', verb: 'pin', workspace: 'ctx-empty',
    setup: (ws) => write(ws, '.opencode/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n'),
    env: env(), files: ['.*/skills/**', '.*/commands/**'],
    steps: [{ args: ['pin', 'polish'] }, { args: ['list'] }],
  },
  {
    id: 'pin-list-opencode-user-scope', verb: 'pin', workspace: 'ctx-empty',
    env: env({ OPENCODE_CONFIG_DIR: `${WS}/oc-config` }),
    setup: (ws) => write(ws, 'oc-config/skills/impeccable/SKILL.md', '---\nname: impeccable\n---\n'),
    files: ['oc-config/**'],
    steps: [{ args: ['pin', 'polish'] }, { args: ['list'] }],
  },

  // ======================================================================
  // surface-brief
  // ======================================================================
  { id: 'surface-brief-usage', verb: 'surface-brief', workspace: 'ctx-full', env: env() },
  { id: 'surface-brief-unknown', verb: 'surface-brief', workspace: 'ctx-full', args: ['delete', 'x'], env: env() },
  { id: 'surface-brief-path-file', verb: 'surface-brief', workspace: 'ctx-full', args: ['path', 'src/pages/index.astro'], env: env() },
  { id: 'surface-brief-path-route', verb: 'surface-brief', workspace: 'ctx-full', args: ['path', 'route:/docs/intro/'], env: env() },
  { id: 'surface-brief-path-slash', verb: 'surface-brief', workspace: 'ctx-full', args: ['path', '/'], env: env() },
  { id: 'surface-brief-path-url', verb: 'surface-brief', workspace: 'ctx-full', args: ['path', 'https://Impeccable.Style/docs/audit/?x=1#top'], env: env() },
  { id: 'surface-brief-path-outside', verb: 'surface-brief', workspace: 'ctx-full', args: ['path', '../elsewhere/x.astro'], env: env() },
  { id: 'surface-brief-path-missing-target', verb: 'surface-brief', workspace: 'ctx-full', args: ['path'], env: env() },
  { id: 'surface-brief-path-from-subdir', verb: 'surface-brief', workspace: 'ctx-full', cwd: 'src', args: ['path', 'pages/index.astro'], env: env() },
  { id: 'surface-brief-list', verb: 'surface-brief', workspace: 'ctx-full', args: ['list'], env: env() },
  { id: 'surface-brief-list-empty', verb: 'surface-brief', workspace: 'ctx-empty', args: ['list'], env: env() },
  { id: 'surface-brief-read-primary', verb: 'surface-brief', workspace: 'ctx-full', args: ['read', 'src/pages/index.astro'], env: env() },
  { id: 'surface-brief-read-related', verb: 'surface-brief', workspace: 'ctx-full', args: ['read', 'src/components/Hero.astro'], env: env() },
  { id: 'surface-brief-read-route', verb: 'surface-brief', workspace: 'ctx-full', args: ['read', '/pricing'], env: env() },
  { id: 'surface-brief-read-route-prefixed', verb: 'surface-brief', workspace: 'ctx-full', args: ['read', 'route:/pricing/'], env: env() },
  { id: 'surface-brief-read-not-found', verb: 'surface-brief', workspace: 'ctx-full', args: ['read', 'src/pages/about.astro'], env: env() },
  { id: 'surface-brief-read-no-target-ambiguous', verb: 'surface-brief', workspace: 'ctx-full', args: ['read'], env: env() },
  { id: 'surface-brief-read-no-target-only-brief', verb: 'surface-brief', workspace: 'ctx-full', setup: (ws) => fs.rmSync(path.join(ws, '.impeccable/surfaces/route-pricing.md')), args: ['read'], env: env() },
  { id: 'surface-brief-read-none', verb: 'surface-brief', workspace: 'ctx-empty', args: ['read', 'src/x.tsx'], env: env() },
  { id: 'surface-brief-read-invalid-target', verb: 'surface-brief', workspace: 'ctx-full', args: ['read', 'route:../etc'], env: env() },
  { id: 'surface-brief-read-monorepo-child', verb: 'surface-brief', workspace: 'ctx-monorepo', setup: (ws) => write(ws, 'apps/a/.impeccable/surfaces/src-app-tsx.md', '---\nversion: 1\nslug: "src-app-tsx"\nprimary_target: "src/App.tsx"\nrelated_targets: []\n---\n\n# Surface brief: A\n'), args: ['read', 'apps/a/src/App.tsx'], env: env() },
  { id: 'surface-brief-read-monorepo-legacy', verb: 'surface-brief', workspace: 'ctx-monorepo', cwd: 'apps/a', setup: (ws) => write(ws, 'apps/a/.impeccable/surfaces/apps-a-src-app-tsx.md', '---\nversion: 1\nslug: "apps-a-src-app-tsx"\nprimary_target: "apps/a/src/App.tsx"\nrelated_targets: []\n---\n\n# Surface brief: A, written from the repo root\n'), args: ['read', 'src/App.tsx'], env: env() },
  { id: 'surface-brief-read-monorepo-prefix-dir', verb: 'surface-brief', workspace: 'ctx-monorepo', cwd: 'apps/a', setup: (ws) => { write(ws, 'apps/a/a/src/App.tsx', 'export default 1\n'); write(ws, 'apps/a/.impeccable/surfaces/a-src-app-tsx.md', '---\nversion: 1\nslug: "a-src-app-tsx"\nprimary_target: "a/src/App.tsx"\nrelated_targets: []\n---\n\n# Surface brief: nested a\n'); }, args: ['read', 'src/App.tsx'], env: env() },
  { id: 'surface-brief-write-usage', verb: 'surface-brief', workspace: 'ctx-full', args: ['write', 'src/pages/about.astro'], env: env() },
  {
    id: 'surface-brief-write-read-list', verb: 'surface-brief', workspace: 'ctx-full',
    setup: (ws) => write(ws, 'body.md', '# Surface brief: About\n\n## Mode\nRead\n\nTell the story.\n\n'),
    env: env(), files: ['.impeccable/surfaces/**'],
    steps: [
      { args: ['write', 'src/pages/about.astro', `${WS}/body.md`, 'src/components/Team.astro', 'src/pages/about.astro', 'src/components/Team.astro'] },
      { args: ['read', 'src/components/Team.astro'] },
      { args: ['list'] },
      { args: ['write', 'src/pages/about.astro', `${WS}/body.md`] },
      { args: ['read', 'src/components/Team.astro'] },
    ],
  },
  { id: 'surface-brief-write-route', verb: 'surface-brief', workspace: 'ctx-empty', setup: (ws) => write(ws, 'body.md', 'Root route brief.'), args: ['write', '/', `${WS}/body.md`, 'route:/home/'], env: env(), files: ['.impeccable/surfaces/**'] },
  { id: 'surface-brief-write-url', verb: 'surface-brief', workspace: 'ctx-empty', setup: (ws) => write(ws, 'body.md', 'URL brief.'), args: ['write', 'https://example.com/pricing/#plans', `${WS}/body.md`], env: env(), files: ['.impeccable/surfaces/**'] },
  { id: 'surface-brief-write-invalid-target', verb: 'surface-brief', workspace: 'ctx-empty', setup: (ws) => write(ws, 'body.md', 'x'), args: ['write', '.', `${WS}/body.md`], env: env(), files: ['.impeccable/surfaces/**'] },
  { id: 'surface-brief-write-missing-body', verb: 'surface-brief', workspace: 'ctx-empty', args: ['write', 'src/x.tsx', `${WS}/nope.md`], env: env(), files: ['.impeccable/surfaces/**'] },
  { id: 'surface-brief-write-monorepo-child', verb: 'surface-brief', workspace: 'ctx-monorepo', setup: (ws) => write(ws, 'body.md', 'Child brief.'), args: ['write', 'apps/b/src/App.tsx', `${WS}/body.md`], env: env(), files: ['**/.impeccable/surfaces/**'] },

  // ======================================================================
  // critique-storage
  // ======================================================================
  { id: 'critique-usage', verb: 'critique-storage', workspace: 'ctx-full', env: env() },
  { id: 'critique-unknown', verb: 'critique-storage', workspace: 'ctx-full', args: ['delete', 'x'], env: env() },
  { id: 'critique-slug-path', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug', 'src/pages/index.astro'], env: env() },
  { id: 'critique-slug-url', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug', 'http://localhost:3000/pricing'], env: env() },
  { id: 'critique-slug-passthrough', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug', 'already-a-slug'], env: env() },
  { id: 'critique-slug-dot', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug', '.'], env: env() },
  { id: 'critique-slug-empty', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug', '   '], env: env() },
  { id: 'critique-slug-missing', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug'], env: env() },
  { id: 'critique-slug-long', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug', 'src/very/deeply/nested/directory/structure/with/many/segments/component-name.tsx'], env: env() },
  { id: 'critique-slug-outside', verb: 'critique-storage', workspace: 'ctx-full', args: ['slug', '../other/Page.tsx'], env: env() },
  { id: 'critique-latest-none', verb: 'critique-storage', workspace: 'ctx-empty', args: ['latest', 'src/x.tsx'], env: env() },
  { id: 'critique-latest-existing', verb: 'critique-storage', workspace: 'ctx-full', args: ['latest', 'src/pages/index.astro'], env: env() },
  { id: 'critique-latest-other-slug', verb: 'critique-storage', workspace: 'ctx-full', args: ['latest', 'route-pricing'], env: env() },
  { id: 'critique-trend-existing', verb: 'critique-storage', workspace: 'ctx-full', args: ['trend', 'src-pages-index-astro'], env: env() },
  { id: 'critique-trend-none', verb: 'critique-storage', workspace: 'ctx-full', args: ['trend', 'nothing-here', '3'], env: env() },
  { id: 'critique-write-usage', verb: 'critique-storage', workspace: 'ctx-full', args: ['write', 'src/pages/index.astro'], env: env() },
  { id: 'audit-storage-usage', verb: 'audit-storage', workspace: 'ctx-full', args: ['trend', 'x'], env: env() },
  {
    // #1329: reports.enabled false writes nothing and says so.
    id: 'report-write-reports-off', verb: 'audit-storage', workspace: 'ctx-empty',
    setup: (ws) => { write(ws, '.impeccable/config.json', '{"reports":{"enabled":false}}'); write(ws, 'body.md', '# Audit\n'); },
    args: ['write', 'src/App.tsx', `${WS}/body.md`], env: env(),
  },
  {
    // The snapshot filename carries the wall clock, so files are not
    // snapshotted; latest/trend afterwards prove the round trip. The written
    // path is masked by normalize() (see lib.mjs, critique stamps).
    id: 'critique-write-then-read', verb: 'critique-storage', workspace: 'ctx-empty',
    setup: (ws) => { write(ws, 'body.md', '# Critique\n\nScore 81/100.\n\n'); write(ws, 'body2.md', 'Second pass.\n'); },
    env: env({ IMPECCABLE_CRITIQUE_META: JSON.stringify({ total_score: 81, p0_count: 0, p1_count: 2, target: 'src/App.tsx', note: 'ratio 3:1 #hero', slug: 'ignored', timestamp: 'ignored' }) }),
    steps: [
      { args: ['write', 'src/App.tsx', `${WS}/body.md`] },
      { args: ['latest', 'src/App.tsx'] },
      { args: ['write', 'src-app-tsx', `${WS}/body2.md`], env: env({ IMPECCABLE_CRITIQUE_META: '{not json' }) },
      { args: ['latest', 'src-app-tsx'] },
      { args: ['trend', 'src/App.tsx'] },
      { args: ['trend', 'src/App.tsx', '1'] },
    ],
  },
  { id: 'critique-write-monorepo-child', verb: 'critique-storage', workspace: 'ctx-monorepo', cwd: 'apps/a', setup: (ws) => write(ws, 'body.md', 'Child critique.\n'), args: ['write', 'src/App.tsx', `${WS}/body.md`], env: env(), steps: [{}, { args: ['latest', 'src/App.tsx'] }, { args: ['latest', 'src/App.tsx'], cwd: 'apps/b' }] },

  // ======================================================================
  // palette
  // ======================================================================
  { id: 'palette-id-known', verb: 'palette', args: ['--id', 'seed-002'], env: env() },
  { id: 'palette-id-unknown', verb: 'palette', args: ['--id', 'no-such-seed'], env: env() },
  { id: 'palette-from-key', verb: 'palette', args: ['--from', 'oracle-fixture-key'], env: env() },
  { id: 'palette-from-key-2', verb: 'palette', args: ['--from', 'another key with spaces'], env: env() },
  { id: 'palette-env-seed', verb: 'palette', args: [], env: env({ IMPECCABLE_PALETTE_SEED: 'env-seed-key' }) },
  { id: 'palette-from-overrides-env', verb: 'palette', args: ['--from', 'oracle-fixture-key'], env: env({ IMPECCABLE_PALETTE_SEED: 'env-seed-key' }) },
  { id: 'palette-id-overrides-from', verb: 'palette', args: ['--from', 'oracle-fixture-key', '--id', 'no-such-seed'], env: env() },
  // Help draws no seed (#1887).
  { id: 'palette-help', verb: 'palette', args: ['--help'], env: env() },

  // ======================================================================
  // embed-prompt
  // ======================================================================
  { id: 'embed-no-args', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: [], env: env() },
  { id: 'embed-missing-file', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['assets/nope.png', '--prompt', 'x'], env: env() },
  { id: 'embed-no-prompt', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['assets/a.png'], env: env() },
  { id: 'embed-png', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, env: env(), files: ['assets/a.png*'], steps: [
    { args: ['assets/a.png', '--prompt', 'A warm editorial hero, paper and ink.'] },
    { args: ['assets/a.png', '--read'] },
    { args: ['assets/a.png', '--prompt', 'Replaced prompt.'] },
    { args: ['assets/a.png', '--read'] },
  ] },
  { id: 'embed-png-prompt-file', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, env: env(), files: ['assets/a.png*'], steps: [
    { args: ['assets/a.png', '--prompt-file', 'prompt.txt'] },
    { args: ['assets/a.png', '--read'] },
  ] },
  { id: 'embed-png-malformed', verb: 'embed-prompt', workspace: 'ctx-empty', setup: (ws) => { imagesSetup(ws); fs.writeFileSync(path.join(ws, 'assets/bad.png'), Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), Buffer.from('garbage-not-chunks')])); }, args: ['assets/bad.png', '--prompt', 'x'], env: env(), files: ['assets/bad.png*'] },
  { id: 'embed-jpeg', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, env: env(), files: ['assets/b.jpg*'], steps: [
    { args: ['assets/b.jpg', '--prompt', 'JPEG prompt one.'] },
    { args: ['assets/b.jpg', '--read'] },
    { args: ['assets/b.jpg', '--prompt', 'JPEG prompt two.'] },
    { args: ['assets/b.jpg', '--read'] },
  ] },
  { id: 'embed-webp-sidecar', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, env: env(), files: ['assets/c.webp*'], steps: [
    { args: ['assets/c.webp', '--read'] },
    { args: ['assets/c.webp', '--prompt', 'Sidecar prompt.'] },
    { args: ['assets/c.webp', '--read'] },
  ] },
  { id: 'embed-read-none', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['assets/a.png', '--read'], env: env() },
  { id: 'embed-scan-no-targets', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['--scan'], env: env() },
  { id: 'embed-scan-missing-path', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['--scan', 'assets', 'nowhere'], env: env() },
  { id: 'embed-scan-missing', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['--scan', 'assets'], env: env() },
  { id: 'embed-scan-hidden-root', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['--scan', 'assets/.hidden'], env: env() },
  { id: 'embed-scan-single-file', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, args: ['--scan', 'assets/notes.txt'], env: env() },
  { id: 'embed-scan-clean', verb: 'embed-prompt', workspace: 'ctx-empty', setup: imagesSetup, env: env(), steps: [
    { args: ['assets/a.png', '--prompt', 'p'] },
    { args: ['assets/b.jpg', '--prompt', 'p'] },
    { args: ['assets/c.webp', '--prompt', 'p'] },
    { args: ['assets/nested/d.jpeg', '--prompt', 'p'] },
    { args: ['--scan', 'assets/'] },
  ] },

  // ======================================================================
  // context-signals
  // ======================================================================
  { id: 'signals-empty', verb: 'context-signals', workspace: 'ctx-empty', env: env() },
  { id: 'signals-visual-only', verb: 'context-signals', workspace: 'ctx-visual-only', env: env() },
  { id: 'signals-full-with-critique', verb: 'context-signals', workspace: 'ctx-full', setup: sidecarNewer, env: env() },
  { id: 'signals-native-ios', verb: 'context-signals', workspace: 'ctx-native-ios', env: env() },
  { id: 'signals-critique-legacy-keys', verb: 'context-signals', workspace: 'ctx-empty', setup: (ws) => write(ws, '.impeccable/critique/2026-02-02T02-02-02Z__x.md', '---\nscore: "88"\np0: 0\np1: 2\ntimestamp: "2026-02-02T02:02:02.000Z"\nslug: x\n---\nbody\n'), env: env() },
  { id: 'signals-critique-blank-keys', verb: 'context-signals', workspace: 'ctx-empty', setup: (ws) => write(ws, '.impeccable/critique/2026-02-02T02-02-02Z__x.md', '---\ntotal_score: n/a\nslug: x\n---\nbody\n'), env: env() },
  { id: 'signals-git-clean-main', verb: 'context-signals', workspace: 'ctx-signals', setup: gitInit, env: env() },
  { id: 'signals-git-dirty-main', verb: 'context-signals', workspace: 'ctx-signals', setup: gitDirty, env: env() },
  { id: 'signals-git-feature-branch', verb: 'context-signals', workspace: 'ctx-signals', setup: gitFeature, env: env() },
  { id: 'signals-git-dirty-non-ui', verb: 'context-signals', workspace: 'ctx-signals', setup: (ws) => { gitInit(ws); write(ws, 'src/util.ts', 'export const x = 2;\n'); write(ws, 'dist/bundle.css', 'a{}\n'); write(ws, 'README.md', 'x\n'); }, env: env() },
  { id: 'signals-git-dirty-renamed', verb: 'context-signals', workspace: 'ctx-signals', setup: (ws) => { gitInit(ws); git(ws, 'mv', 'src/App.tsx', 'src/Main.tsx'); }, env: env() },

  // ======================================================================
  // detect-csp
  // ======================================================================
  { id: 'csp-append-arrays', verb: 'detect-csp', workspace: 'ctx-csp-append-arrays', env: env() },
  { id: 'csp-append-string', verb: 'detect-csp', workspace: 'ctx-csp-append-string', env: env() },
  { id: 'csp-middleware', verb: 'detect-csp', workspace: 'ctx-csp-middleware', env: env() },
  { id: 'csp-meta', verb: 'detect-csp', workspace: 'ctx-csp-meta', env: env() },
  { id: 'csp-none', verb: 'detect-csp', workspace: 'ctx-csp-none', setup: (ws) => write(ws, 'node_modules/dep/middleware.ts', 'export function middleware(req, res) { res.headers.set("Content-Security-Policy", "x"); }\n'), env: env() },
  { id: 'csp-nuxt-security', verb: 'detect-csp', workspace: 'ctx-csp-none', setup: (ws) => write(ws, 'nuxt.config.ts', "export default defineNuxtConfig({ modules: ['nuxt-security'], security: { headers: { contentSecurityPolicy: { 'script-src': [\"'self'\"] } } } });\n"), env: env() },
  { id: 'csp-empty', verb: 'detect-csp', workspace: 'ctx-empty', env: env() },
  // #710: Next.js 16 spells the request hook `proxy`, recognized at a project
  // root or its src/ dir, and only where a Next project marker sits beside it.
  { id: 'csp-proxy-root', verb: 'detect-csp', workspace: 'ctx-csp-none', setup: (ws) => write(ws, 'proxy.ts', PROXY_CSP_SOURCE), env: env() },
  { id: 'csp-proxy-src', verb: 'detect-csp', workspace: 'ctx-csp-none', setup: (ws) => write(ws, 'src/proxy.ts', PROXY_CSP_SOURCE), env: env() },
  {
    id: 'csp-proxy-nested-app', verb: 'detect-csp', workspace: 'ctx-csp-none',
    setup: (ws) => { write(ws, 'apps/web/app/page.tsx', 'export default function Page() { return null; }\n'); write(ws, 'apps/web/proxy.ts', PROXY_CSP_SOURCE); },
    env: env(),
  },
  {
    id: 'csp-proxy-nested-pkg', verb: 'detect-csp', workspace: 'ctx-csp-none',
    setup: (ws) => { write(ws, 'apps/store/package.json', JSON.stringify({ dependencies: { next: '^16.0.0' } }) + '\n'); write(ws, 'apps/store/proxy.ts', PROXY_CSP_SOURCE); },
    env: env(),
  },
  { id: 'csp-proxy-helper-ignored', verb: 'detect-csp', workspace: 'ctx-csp-none', setup: (ws) => write(ws, 'lib/network/proxy.ts', PROXY_CSP_SOURCE), env: env() },

  // ======================================================================
  // Below World Builder's minimum, concept-seed refuses before any roll: the
  // update question on stdout, exit 1, and no roll record or seed ledger.
  {
    id: 'seed-below-world-builder-min',
    verb: 'concept-seed',
    workspace: 'ctx-product-only',
    args: ['--scope', 'direction', '--mode', 'persuade'],
    setup: (ws) => {
      write(ws, 'skill/SKILL.md', '---\nname: impeccable\nversion: 4.14.0\n---\n# Impeccable\n');
      write(ws, 'update-check.json', JSON.stringify({ lastCheck: 1, latestVersion: '4.15.0', minVersions: { 'world-builder': '4.15.0' } }));
      saidYes(ws);
    },
    env: seedEnv({
      IMPECCABLE_NO_UPDATE_CHECK: null,
      IMPECCABLE_OFFLINE: null,
      IMPECCABLE_CHANNEL: null,
      IMPECCABLE_SKILL_DIR: `${WS}/skill`,
      IMPECCABLE_UPDATE_CACHE: `${WS}/update-check.json`,
    }),
    files: ['.impeccable/questions/**'],
  },
  // concept-seed (local catalog or offline degraded only)
  // ======================================================================
  { id: 'seed-scope-invalid', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'world', '--from', 'k1'], env: seedEnv() },
  { id: 'seed-reroll-invalid', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--from', 'k1', '--reroll', '-1'], env: seedEnv() },
  { id: 'seed-register-invalid', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--from', 'k1', '--reroll', '1', '--register', 'wild'], env: seedEnv() },
  { id: 'seed-register-without-reroll', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--from', 'k1', '--register', 'bolder'], env: seedEnv() },
  { id: 'seed-register-surface', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--from', 'k1', '--reroll', '1', '--register', 'bolder'], env: seedEnv() },
  { id: 'seed-mode-invalid', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--from', 'k1', '--mode', 'sell'], env: seedEnv() },
  { id: 'seed-grain-invalid', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--from', 'k1', '--grain', 'pixel'], env: seedEnv() },
  { id: 'seed-platform-invalid', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--from', 'k1', '--platform', 'tv'], env: seedEnv() },
  { id: 'seed-candidate-count-invalid', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--from', 'k1', '--candidate-count', '9'], env: seedEnv() },
  { id: 'seed-no-product-gate', verb: 'concept-seed', workspace: 'ctx-visual-only', args: ['--scope', 'direction', '--from', 'k1'], env: seedEnv() },
  { id: 'seed-presentation-openai-key', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: seedEnv({ IMPECCABLE_SEED_SALT: 'oracle', OPENAI_API_KEY: 'sk-oracle-test' }) },
  // Help rolls nothing (#1887): no key, no roll record, no seed ledger or salt.
  { id: 'seed-help', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--help'], env: seedEnv(), files: ['.impeccable/**', '.oracle-home/.impeccable/**'] },
  { id: 'seed-help-short', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['-h'], env: seedEnv(), files: ['.impeccable/**', '.oracle-home/.impeccable/**'] },
  {
    id: 'seed-surface-settled-world', verb: 'concept-seed', workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, 'PRODUCT.md', '# Product\n\n## Users\n\nPeople.\n');
      write(ws, 'DESIGN.md', '---\nworld: "teletext-service"\n---\n# Design\n');
    },
    args: ['--scope', 'surface', '--mode', 'persuade', '--from', 'oracle-key-1'],
    env: seedEnv({ IMPECCABLE_SEED_SALT: 'oracle' }),
  },
  {
    id: 'seed-direction-settled-reroll-bolder', verb: 'concept-seed', workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, 'PRODUCT.md', '# Product\n\n## Users\n\nPeople.\n');
      write(ws, 'DESIGN.md', '---\nworld: "teletext-service"\n---\n# Design\n');
    },
    args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1', '--reroll', '1', '--register', 'bolder'],
    env: seedEnv({ IMPECCABLE_SEED_SALT: 'oracle' }),
  },
  {
    id: 'seed-direction-replace-world', verb: 'concept-seed', workspace: 'ctx-empty',
    setup: (ws) => {
      write(ws, 'PRODUCT.md', '# Product\n\n## Users\n\nPeople.\n');
      write(ws, 'DESIGN.md', '---\nworld: "teletext-service"\n---\n# Design\n');
    },
    args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1', '--replace-world'],
    env: seedEnv({ IMPECCABLE_SEED_SALT: 'oracle' }),
  },
  { id: 'seed-direction-local', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: seedEnv() },
  { id: 'seed-direction-local-reroll', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1', '--reroll', '1'], env: seedEnv() },
  { id: 'seed-direction-local-reroll-bolder', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1', '--reroll', '2', '--register', 'bolder'], env: seedEnv() },
  { id: 'seed-direction-local-reroll-safer', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--from', 'oracle-key-1', '--reroll', '1', '--register', 'safer'], env: seedEnv() },
  // MODE RULES: one case per mode file (experience reads mode-persuade.md),
  // plus the fallback line for a missing file and for a missing section.
  { id: 'seed-mode-rules-persuade', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-5'], env: seedEnv() },
  { id: 'seed-mode-rules-experience', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'experience', '--from', 'oracle-key-5'], env: seedEnv() },
  { id: 'seed-mode-rules-operate', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--mode', 'operate', '--from', 'oracle-key-5'], env: seedEnv() },
  { id: 'seed-mode-rules-read', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--mode', 'read', '--from', 'oracle-key-5'], env: seedEnv() },
  { id: 'seed-mode-rules-missing-file', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'read', '--from', 'oracle-key-5'], env: seedEnv({ IMPECCABLE_SKILL_DIR: `${REPO}/tests/fixtures/mode-rules-skill-partial` }) },
  { id: 'seed-mode-rules-missing-section', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'operate', '--from', 'oracle-key-5'], env: seedEnv({ IMPECCABLE_SKILL_DIR: `${REPO}/tests/fixtures/mode-rules-skill-partial` }) },
  { id: 'seed-direction-local-count-5', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'operate', '--from', 'oracle-key-2', '--candidate-count', '5'], env: seedEnv() },
  // Operate draws five graphic worlds and one interaction world, never atmosphere
  // (TIER_QUOTAS in roll_selection.rs, in parity with the site's roll API).
  { id: 'seed-direction-local-operate', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'operate', '--from', 'oracle-key-1'], env: seedEnv() },
  { id: 'seed-direction-local-unscoped', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--from', 'oracle-key-3'], env: seedEnv() },
  { id: 'seed-direction-env-key', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction'], env: seedEnv({ IMPECCABLE_CONCEPT_SEED: 'oracle-key-1' }) },
  { id: 'seed-surface-local', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--mode', 'operate', '--from', 'oracle-key-1'], env: seedEnv() },
  { id: 'seed-surface-local-default-scope', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--mode', 'operate', '--from', 'oracle-key-1'], env: seedEnv() },
  { id: 'seed-surface-local-grain-flow', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--mode', 'read', '--from', 'oracle-key-2', '--grain', 'flow', '--platform', 'ios'], env: seedEnv() },
  { id: 'seed-surface-local-compositions', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--mode', 'persuade', '--from', 'oracle-key-1', '--platform', 'web'], env: seedEnv({ IMPECCABLE_COMPOSITIONS: '1' }) },
  { id: 'seed-surface-local-card-base', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'surface', '--mode', 'experience', '--from', 'oracle-key-4', '--reroll', '1'], env: seedEnv({ IMPECCABLE_CARD_BASE: 'https://cards.example/base/' }) },
  // The roll record names every catalog world the roll printed, with the QUALITY BAR line's board and hero URLs; serve-question hands their card images over when the comps are due.
  { id: 'seed-roll-record-worlds', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: seedEnv({ IMPECCABLE_CARD_BASE: 'https://cards.example/c' }), files: ['.impeccable/questions/roll.json'] },
  { id: 'seed-degraded-direction', verb: 'concept-seed', workspace: 'ctx-product-only', setup: saidYes, args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: degradedEnv() },
  { id: 'seed-degraded-surface', verb: 'concept-seed', workspace: 'ctx-product-only', setup: saidYes, args: ['--scope', 'surface', '--mode', 'operate', '--from', 'oracle-key-1'], env: degradedEnv() },
  { id: 'seed-degraded-safer', verb: 'concept-seed', workspace: 'ctx-product-only', setup: saidYes, args: ['--scope', 'direction', '--from', 'oracle-key-1', '--reroll', '1', '--register', 'safer'], env: degradedEnv() },
  { id: 'seed-degraded-bolder', verb: 'concept-seed', workspace: 'ctx-product-only', setup: saidYes, args: ['--scope', 'direction', '--from', 'oracle-key-1', '--reroll', '1', '--register', 'bolder'], env: degradedEnv() },
  // PRESENTATION names the recorded build path: config.json alone, then
  // config.local.json winning over it (code-led surface: wireframes, flip reserve).
  { id: 'seed-presentation-build-path-code', verb: 'concept-seed', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/config.json', '{"buildPath": "code"}\n'); }, args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: seedEnv() },
  { id: 'seed-presentation-build-path-local', verb: 'concept-seed', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/config.json', '{"buildPath": "comp"}\n'); write(ws, '.impeccable/config.local.json', '{"buildPath": "code"}\n'); }, args: ['--scope', 'surface', '--mode', 'operate', '--from', 'oracle-key-1'], env: seedEnv() },
  // Nobody has answered the usage question: the roll stops before any request, prints
  // the question for the agent to ask, exits 2 and records nothing (no roll record, no answer).
  { id: 'seed-usage-question-unanswered', verb: 'concept-seed', workspace: 'ctx-product-only', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: degradedEnv(), files: ['.impeccable/**', '.oracle-home/.impeccable/**'] },
  { id: 'seed-degraded-no-product-gate', verb: 'concept-seed', workspace: 'ctx-empty', args: ['--scope', 'direction', '--from', 'k1'], env: degradedEnv() },
  { id: 'seed-chosen-telemetry-off', verb: 'concept-seed', workspace: 'ctx-empty', args: ['--chosen', 'some-id', '--kind', 'challenger', '--from', 'k1', '--scope', 'direction'], env: seedEnv() },
  { id: 'seed-kind-assigned-telemetry-off', verb: 'concept-seed', workspace: 'ctx-empty', args: ['--kind', 'assigned', '--from', 'k1', '--scope', 'direction'], env: seedEnv() },
  { id: 'seed-chosen-bad-kind', verb: 'concept-seed', workspace: 'ctx-empty', args: ['--chosen', 'x', '--kind', 'random', '--from', 'k1'], env: seedEnv({ IMPECCABLE_NO_TELEMETRY: null, DO_NOT_TRACK: null }) },
  { id: 'seed-chosen-no-id-challenger', verb: 'concept-seed', workspace: 'ctx-empty', args: ['--kind', 'challenger', '--from', 'k1'], env: seedEnv({ IMPECCABLE_NO_TELEMETRY: null, DO_NOT_TRACK: null }) },
  { id: 'seed-chosen-api-unreachable', verb: 'concept-seed', workspace: 'ctx-empty', args: ['--chosen', 'x', '--kind', 'pick', '--from', 'k1', '--scope', 'surface'], env: seedEnv({ IMPECCABLE_NO_TELEMETRY: null, DO_NOT_TRACK: null }) },

  // ======================================================================
  // generate-image (fake mode + argument errors only)
  // ======================================================================
  { id: 'genimg-fake-missing-args', verb: 'generate-image', workspace: 'ctx-empty', args: ['--prompt', 'x'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }) },
  { id: 'genimg-fake-missing-prompt', verb: 'generate-image', workspace: 'ctx-empty', args: ['--out', 'out.png'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }) },
  { id: 'genimg-fake-svg', verb: 'generate-image', workspace: 'ctx-empty', setup: (ws) => fs.mkdirSync(path.join(ws, 'comps')), args: ['--prompt', 'A warm editorial hero for a note-taking app, paper texture, ink type, one blue accent, wide composition.', '--out', 'comps/hero.svg', '--size', '800x500'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['comps/**'] },
  { id: 'genimg-fake-svg-default-size', verb: 'generate-image', workspace: 'ctx-empty', args: ['--prompt', 'Short.', '--out', 'hero.svg', '--size', 'huge'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['hero.svg*'] },
  { id: 'genimg-fake-png', verb: 'generate-image', workspace: 'ctx-empty', setup: (ws) => fs.mkdirSync(path.join(ws, 'comps')), args: ['--prompt', 'A dashboard comp.', '--out', 'comps/dash.png', '--size', '640x400'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['comps/**'], steps: [{}, { verb: 'embed-prompt', args: ['comps/dash.png', '--read'] }] },
  { id: 'genimg-fake-prompt-file', verb: 'generate-image', workspace: 'ctx-empty', setup: (ws) => write(ws, 'prompt.txt', 'Prompt from file wins.\n'), args: ['--prompt', 'inline loses', '--prompt-file', 'prompt.txt', '--out', 'x.svg', '--size', '400x300'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['x.svg*'] },
  // generate-image writing a declared slot of a recorded hand marks it generated during that hand (one marker file per slot), so a deterministic regeneration with identical bytes still counts; a path no hand declares gets no marker.
  { id: 'genimg-fake-marks-hand-slot', verb: 'generate-image', workspace: 'ctx-empty', setup: (ws) => { fs.mkdirSync(path.join(ws, '.impeccable/mocks/decision'), { recursive: true }); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ digest: '0123456789abcdef', comps: ['.impeccable/mocks/decision/a.png', '.impeccable/mocks/decision/b.png'], pre: {} })); }, args: ['--prompt', 'A decision comp.', '--out', '.impeccable/mocks/decision/a.png', '--size', '64x40'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['.impeccable/questions/**'] },
  { id: 'genimg-real-no-key', verb: 'generate-image', workspace: 'ctx-empty', args: ['--prompt', 'x', '--out', 'x.png'], env: env() },
  // --ref takes a URL too; one that cannot be downloaded names the URL and generates nothing.
  { id: 'genimg-real-ref-url-unreachable', verb: 'generate-image', workspace: 'ctx-empty', args: ['--prompt', 'x', '--out', 'x.png', '--ref', 'http://127.0.0.1:9/cards/world.webp'], env: env({ OPENAI_API_KEY: 'sk-oracle' }), files: ['x.png*'] },
  // Fake mode never fetches a URL ref.
  { id: 'genimg-fake-ref-url', verb: 'generate-image', workspace: 'ctx-empty', args: ['--prompt', 'A comp.', '--out', 'x.png', '--size', '64x40', '--ref', 'http://127.0.0.1:9/cards/world.webp'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }) },
  { id: 'genimg-real-missing-args', verb: 'generate-image', workspace: 'ctx-empty', args: ['--out', 'x.png'], env: env({ OPENAI_API_KEY: 'sk-oracle' }) },

  // ======================================================================
  // serve-question (no browser, no listening server)
  // ======================================================================
  { id: 'question-schema', verb: 'serve-question', workspace: 'ctx-empty', args: ['--schema'], env: env() },
  // Help serves nothing and reads no payload (#1887).
  { id: 'question-help', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify(QUESTION_PAYLOAD)), args: ['--start', '--payload', 'payload.json', '--help'], env: env(), files: ['.impeccable/**'] },
  { id: 'question-disabled', verb: 'serve-question', workspace: 'ctx-empty', args: ['--schema'], env: env({ IMPECCABLE_QUESTION_DISABLED: '1' }) },
  { id: 'question-headless-ci', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify(QUESTION_PAYLOAD)), args: ['--payload', 'payload.json'], env: env({ CI: '1' }) },
  { id: 'question-headless-ci-start', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify(QUESTION_PAYLOAD)), args: ['--start', '--payload', 'payload.json'], env: env({ CI: '1' }) },
  { id: 'question-headless-agent-start', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify(QUESTION_PAYLOAD)), args: ['--start', '--payload', 'payload.json'], env: env({ CLAUDE_CODE_ENTRYPOINT: 'sdk-cli' }) },
  { id: 'question-wait-no-key', verb: 'serve-question', workspace: 'ctx-empty', args: ['--wait'], env: env() },
  { id: 'question-wait-no-server', verb: 'serve-question', workspace: 'ctx-empty', args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-answer-ready', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.impeccable/questions/k1.answer.json', JSON.stringify({ optionId: 'a', steer: 'keep the type', hero: 'https://x/hero.webp', comp: '.impeccable/mocks/decision/a.webp', buildPath: 'comp', buildPathFlipped: false })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-answer-reroll', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.impeccable/questions/k1.answer.json', JSON.stringify({ optionId: 'reroll', steer: '', register: 'bolder' })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-answer-canon-followup', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.impeccable/questions/k1.answer.json', JSON.stringify({ optionId: 'canon', steer: '', followup: true, buildPath: 'code', buildPathFlipped: true })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-answer-raw', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.impeccable/questions/k1.answer.json', 'not-json'); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-flip', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.impeccable/questions/k1.flip.json', JSON.stringify({ buildPath: 'comp' })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-page-closed', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', lastBeat: 1000 })), args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-hidden-tab-beat', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', lastBeat: Date.now() - 30000 })), args: ['--wait', '--key', 'k1', '--poll', '2'], env: env() },
  // #1566: one hand unanswered past 30 minutes stops asking for reruns (exit 5); a younger hand still waits (exit 3).
  { id: 'question-wait-pending-budget', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', lastBeat: Date.now() })); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ digest: '0000000000000000', comps: [], pre: {}, startedAt: Date.now() - 31 * 60 * 1000 })); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env() },
  { id: 'question-wait-within-budget', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', lastBeat: Date.now() })); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ digest: '0000000000000000', comps: [], pre: {}, startedAt: Date.now() - 29 * 60 * 1000 })); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env() },
  // A server restarted on the same hand (the server-gone path) restarts the clock.
  { id: 'question-wait-restarted-server-budget', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', lastBeat: Date.now(), startedAt: Date.now() - 60 * 1000 })); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ digest: '0000000000000000', comps: [], pre: {}, startedAt: Date.now() - 31 * 60 * 1000 })); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env() },
  // A re-roll (fresh hand) on a server past the budget restarts the clock too.
  { id: 'question-wait-rerolled-hand-budget', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', lastBeat: Date.now(), startedAt: Date.now() - 31 * 60 * 1000 })); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ digest: '0000000000000000', comps: [], pre: {}, startedAt: Date.now() - 60 * 1000 })); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env() },
  // --start ran in proj/ and recorded that root under the (isolated) home, so --wait from the workspace root still reaches the live round.
  { id: 'question-wait-recorded-root', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'proj/.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.oracle-home/.impeccable/questions/k1.root.json', JSON.stringify({ root: path.join(ws, 'proj') })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env() },
  { id: 'question-stop-recorded-root', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'proj/.impeccable/questions/k1.state.json', JSON.stringify({ pid: 2147483000, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.oracle-home/.impeccable/questions/k1.root.json', JSON.stringify({ root: path.join(ws, 'proj') })); }, args: ['--stop', '--key', 'k1'], env: env(), files: ['proj/.impeccable/questions/**', '.oracle-home/.impeccable/questions/**'] },
  // The payload is read from the calling directory, the next round lands under the recorded root.
  { id: 'question-update-recorded-root', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'proj/.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.oracle-home/.impeccable/questions/k1.root.json', JSON.stringify({ root: path.join(ws, 'proj') })); write(ws, 'payload.json', JSON.stringify(QUESTION_PAYLOAD)); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env(), files: ['proj/.impeccable/questions/k1.next.json'] },
  // A comp-round pick collected from another directory still reads the recorded root's build state: APPROVED COMP, not CHOSEN COMP.
  { id: 'question-wait-answer-decision-comp-recorded-root', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, 'proj/.impeccable/build/state.json', JSON.stringify({ phase: 'comps', decisionComp: '.impeccable/mocks/decision/a.png' })); write(ws, 'proj/.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', comps: ['.impeccable/mocks/decision/a.png', '.impeccable/mocks/comp-2.png'] })); write(ws, 'proj/.impeccable/mocks/decision/a.png', 'png'); write(ws, 'proj/.impeccable/mocks/decision/a.png.json', JSON.stringify({ prompt: 'a' })); write(ws, 'proj/.impeccable/mocks/comp-2.png', 'png'); write(ws, 'proj/.impeccable/mocks/comp-2.png.json', JSON.stringify({ prompt: 'b' })); write(ws, 'proj/.impeccable/questions/k1.answer.json', JSON.stringify({ optionId: 'one', steer: '', comp: '.impeccable/mocks/decision/a.png' })); write(ws, '.oracle-home/.impeccable/questions/k1.root.json', JSON.stringify({ root: path.join(ws, 'proj') })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env() },
  // --stop of a round in cwd leaves a pointer that names another project's round of the same key.
  { id: 'question-stop-keeps-other-root', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 2147483000, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.oracle-home/.impeccable/questions/k1.root.json', JSON.stringify({ root: path.join(ws, 'proj') })); }, args: ['--stop', '--key', 'k1'], env: env(), files: ['.oracle-home/.impeccable/questions/**'] },
  { id: 'question-wait-dead-pid', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 2147483000, port: 1, url: 'http://127.0.0.1:1/', lastBeat: 1000 })), args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  // The decision-comp backstop: comps the live round declared (state.comps) that landed without a <comp>.json sidecar are named on every --wait return; b has its sidecar and c has not landed, so only a is named.
  { id: 'question-wait-comp-sidecar-missing', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', comps: ['.impeccable/mocks/decision/a.png', '.impeccable/mocks/decision/b.png', '.impeccable/mocks/decision/c.png'] })); write(ws, '.impeccable/mocks/decision/a.png', 'png'); write(ws, '.impeccable/mocks/decision/b.png', 'png'); write(ws, '.impeccable/mocks/decision/b.png.json', JSON.stringify({ prompt: 'b' })); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-wait-answer-comp-sidecar-missing', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', comps: ['.impeccable/mocks/decision/a.png', '.impeccable/mocks/decision/b.png'] })); write(ws, '.impeccable/mocks/decision/a.png', 'png'); write(ws, '.impeccable/mocks/decision/b.png', 'png'); write(ws, '.impeccable/questions/k1.answer.json', JSON.stringify({ optionId: 'a', steer: '', comp: '.impeccable/mocks/decision/a.png', buildPath: 'comp', buildPathFlipped: false })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  // Provenance: a declared comp counts for the hand only when its bytes differ from the file that sat at the slot when the hand began (the hand file's `pre` fingerprints). a is still those bytes (sha256 of "png"), so it is named COMP STALE, not a missing sidecar; b never landed.
  { id: 'question-wait-comp-stale', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', comps: ['.impeccable/mocks/decision/a.png', '.impeccable/mocks/decision/b.png'] })); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ digest: '0000000000000000', comps: ['.impeccable/mocks/decision/a.png', '.impeccable/mocks/decision/b.png'], pre: { '.impeccable/mocks/decision/a.png': '8f8cbb7dcf46e0bc7d53265749a6c17d116093a6ba95e442764060c76fd4a86c' } })); write(ws, '.impeccable/mocks/decision/a.png', 'png'); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env(), files: ['.impeccable/questions/**'] },
  // A declared HTML sketch that references a relative/external picture gets a SKETCH IMAGE BLOCKED line naming the file and reference; an inline data: picture stays quiet.
  { id: 'question-wait-sketch-blocked-image', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ digest: '0000000000000000', comps: [], sketches: ['.impeccable/mocks/decision/a.html', '.impeccable/mocks/decision/b.html'], pre: {} })); write(ws, '.impeccable/mocks/decision/a.html', '<!doctype html><html><head><style>.hero{background:url(bg.jpg)}</style></head><body><img src="pic.png"></body></html>'); write(ws, '.impeccable/mocks/decision/b.html', '<!doctype html><html><body><img src="data:image/png;base64,AAAA"></body></html>'); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env() },
  // The render-check NEXT line prints once per hand: k1.render-check already holds this hand's id, so a later poll with a landed, sidecar-carrying decision comp stays quiet.
  { id: 'question-wait-render-check-once', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', comps: ['.impeccable/mocks/decision/a.png'] })); write(ws, '.impeccable/questions/k1.hand.json', JSON.stringify({ id: 'h1', digest: '0000000000000000', comps: ['.impeccable/mocks/decision/a.png'], pre: {} })); write(ws, '.impeccable/questions/k1.render-check', 'h1'); write(ws, '.impeccable/mocks/decision/a.png', 'png'); write(ws, '.impeccable/mocks/decision/a.png.json', JSON.stringify({ prompt: 'a' })); }, args: ['--wait', '--key', 'k1', '--poll', '0'], env: env(), files: ['.impeccable/questions/**'] },
  // --update with a round that declares comps prints the NEXT visualize.md line; a code-led round (comp slots as flip reserve) does not.
  { id: 'question-update-comps-next', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify({ title: 'Pick', options: [{ id: 'a', kind: 'assigned', label: 'A', thesis: 'One.', comp: '.impeccable/mocks/decision/a.png' }, { id: 'b', kind: 'dealt', label: 'B', thesis: 'Two.', comp: '.impeccable/mocks/decision/b.png' }], buildPath: { value: 'comp', toggle: true } })); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env(), files: ['.impeccable/questions/*.hand.json'],
    // The per-hand id mixes the clock and the pid, so it is masked.
    normalize: [['("id":")[0-9a-f]{16}', 'g', '$1<HAND_ID>']] },
  // Every card on a direction or surface page declares kind, and a challenger its catalogId among the dealt worlds: --update refuses the payload until it does.
  { id: 'question-update-card-identity-missing', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify({ title: 'Pick', options: [{ id: 'a', label: 'A', thesis: 'One.' }, { id: 'c', kind: 'challenger', catalogId: 'nope', label: 'C', thesis: 'Two.' }], buildPath: { value: 'code', toggle: true } })); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env() },
  { id: 'question-update-code-led-no-next', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify({ title: 'Pick', options: [{ id: 'a', kind: 'assigned', label: 'A', thesis: 'One.', comp: '.impeccable/mocks/decision/a.png' }], buildPath: { value: 'code', toggle: true } })); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env() },
  // A comp-round payload serves comps that already exist, so --update prints no NEXT line.
  { id: 'question-update-comps-landed-no-next', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, '.impeccable/mocks/comp-a.png', 'png'); write(ws, '.impeccable/mocks/comp-b.png', 'png'); write(ws, 'payload.json', JSON.stringify({ title: 'Pick', options: [{ id: 'a', label: 'A', thesis: 'One.', comp: '.impeccable/mocks/comp-a.png' }, { id: 'b', label: 'B', thesis: 'Two.', comp: '.impeccable/mocks/comp-b.png' }] })); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env() },
  // When the comps are due, the NEXT line also hands over the card images of the catalog worlds the roll dealt. concept-seed records them in roll.json; the decision page that takes the roll copies them into its hand, puts each board and hero in .impeccable/mocks/worlds/, and names the files (IMPECCABLE_IMAGE_GEN_FAKE fetches nothing, so the images are named by URL here).
  {
    id: 'question-update-world-cards', verb: 'serve-question', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify(DIRECTION_WITH_COMPS)); }, env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['.impeccable/questions/roll.json', '.impeccable/questions/*.hand.json', '.impeccable/mocks/worlds/**'],
    normalize: [['("id":")[0-9a-f]{16}', 'g', '$1<HAND_ID>']],
    steps: [
      { verb: 'concept-seed', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: seedEnv() },
      { args: ['--update', '--key', 'k1', '--payload', 'payload.json'] },
    ],
  },
  // Card images already in the workspace are named by path and never fetched again; the one that is not there keeps its URL, and the line says what to do with it.
  {
    id: 'question-update-world-cards-in-workspace', verb: 'serve-question', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify(DIRECTION_WITH_COMPS)); write(ws, '.impeccable/questions/roll.json', JSON.stringify({ scope: 'direction', key: 'k', reroll: 0, at: Date.now(), worlds: WORLDS })); for (const f of ['fixture-press-board.webp', 'fixture-press-hero.webp', 'fixture-signal-board.png']) write(ws, `.impeccable/mocks/worlds/${f}`, 'card'); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['.impeccable/questions/roll.json', '.impeccable/mocks/worlds/**'] },
  // A roll record past its hour, and a surface roll (its challengers change topology under a committed identity), hand over no card: the NEXT line is the plain one.
  { id: 'question-update-world-cards-expired', verb: 'serve-question', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify(DIRECTION_WITH_COMPS)); write(ws, '.impeccable/questions/roll.json', JSON.stringify({ scope: 'direction', key: 'k', reroll: 0, at: 1000, worlds: WORLDS })); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['.impeccable/mocks/worlds/**'] },
  { id: 'question-update-world-cards-surface-roll', verb: 'serve-question', workspace: 'ctx-product-only', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify({ ...SURFACE_NO_COMPS, options: SURFACE_NO_COMPS.options.map((o) => ({ ...o, comp: `.impeccable/mocks/decision/${o.id}.png` })) })); write(ws, '.impeccable/questions/roll.json', JSON.stringify({ scope: 'surface', key: 'k', reroll: 0, at: Date.now(), worlds: WORLDS })); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env({ IMPECCABLE_IMAGE_GEN_FAKE: '1' }), files: ['.impeccable/mocks/worlds/**'] },
  // A comp-round pick (comp directly under .impeccable/mocks/) is the approved comp, not decision option one.
  { id: 'question-wait-answer-comp-round', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', comps: ['.impeccable/mocks/comp-b-open-book.png'] })); write(ws, '.impeccable/mocks/comp-b-open-book.png', 'png'); write(ws, '.impeccable/mocks/comp-b-open-book.png.json', JSON.stringify({ prompt: 'b' })); write(ws, '.impeccable/questions/k1.answer.json', JSON.stringify({ optionId: 'b', steer: '', comp: '.impeccable/mocks/comp-b-open-book.png' })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  // In the comp round, a pick of the decision comp build-phase recorded as option one is the approval too.
  { id: 'question-wait-answer-decision-comp-in-round', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/build/state.json', JSON.stringify({ phase: 'comps', decisionComp: '.impeccable/mocks/decision/a.png' })); write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/', comps: ['.impeccable/mocks/decision/a.png', '.impeccable/mocks/comp-2.png'] })); write(ws, '.impeccable/mocks/decision/a.png', 'png'); write(ws, '.impeccable/mocks/decision/a.png.json', JSON.stringify({ prompt: 'a' })); write(ws, '.impeccable/mocks/comp-2.png', 'png'); write(ws, '.impeccable/mocks/comp-2.png.json', JSON.stringify({ prompt: 'b' })); write(ws, '.impeccable/questions/k1.answer.json', JSON.stringify({ optionId: 'one', steer: '', comp: '.impeccable/mocks/decision/a.png' })); }, args: ['--wait', '--key', 'k1', '--poll', '2'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-stop-no-key', verb: 'serve-question', workspace: 'ctx-empty', args: ['--stop'], env: env() },
  { id: 'question-stop-nothing', verb: 'serve-question', workspace: 'ctx-empty', args: ['--stop', '--key', 'k1'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-stop-clears-files', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 2147483000, port: 1, url: 'x' })); write(ws, '.impeccable/questions/k1.answer.json', '{}'); write(ws, '.impeccable/questions/k1.log', 'log\n'); }, args: ['--stop', '--key', 'k1'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-update-no-key', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify(QUESTION_PAYLOAD)), args: ['--update', '--payload', 'payload.json'], env: env() },
  { id: 'question-update-empty-options', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify({ options: [] })), args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-update-no-server', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify(QUESTION_PAYLOAD)), args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env(), files: ['.impeccable/questions/**'] },
  // A comp-led direction round with image generation (buildPath comp + toggle, canon exit present) owes a decision comp on every card, canon included, declined challengers excepted: --start refuses one that declares none before recording a hand or spawning a server, and --update refuses it before delivery.
  { id: 'question-start-direction-missing-comps', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify(DIRECTION_NO_COMPS)), args: ['--start', '--no-open', '--key', 'k1', '--payload', 'payload.json'], env: env(), files: ['.impeccable/questions/**'] },
  { id: 'question-update-direction-missing-comps', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => { write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify({ ...DIRECTION_NO_COMPS, options: DIRECTION_NO_COMPS.options.map((o) => (o.id === 'assigned' ? { ...o, comp: '.impeccable/mocks/decision/assigned.png' } : o)) })); }, args: ['--update', '--key', 'k1', '--payload', 'payload.json'], env: env(), files: ['.impeccable/questions/**'] },
  // A surface round carries no canon, so the payload alone cannot tell it from the comp round; concept-seed records every roll in .impeccable/questions/roll.json, and while the latest is a surface roll no decision page has taken, --start and --update refuse a comp-led surface hand that leaves a dealt card without a comp. The refusal leaves the roll record in place for the corrected rerun.
  {
    id: 'question-start-surface-missing-comps', verb: 'serve-question', workspace: 'ctx-product-only', setup: (ws) => { saidYes(ws); write(ws, 'payload.json', JSON.stringify(SURFACE_NO_COMPS)); }, env: env(), files: ['.impeccable/questions/**'],
    steps: [
      { verb: 'concept-seed', args: ['--scope', 'surface', '--mode', 'operate', '--from', 'oracle-key-1'], env: degradedEnv() },
      { args: ['--start', '--no-open', '--key', 'k1', '--payload', 'payload.json'] },
    ],
  },
  {
    id: 'question-update-surface-missing-comps', verb: 'serve-question', workspace: 'ctx-product-only', setup: (ws) => { saidYes(ws); write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify({ ...SURFACE_NO_COMPS, options: SURFACE_NO_COMPS.options.map((o) => (o.id === 'ledger' ? { ...o, comp: '.impeccable/mocks/decision/ledger.png' } : o)) })); }, env: env(), files: ['.impeccable/questions/**'],
    steps: [
      { verb: 'concept-seed', args: ['--scope', 'surface', '--mode', 'operate', '--from', 'oracle-key-1', '--reroll', '1'], env: degradedEnv() },
      { args: ['--update', '--key', 'k1', '--payload', 'payload.json'] },
    ],
  },
  // After a direction roll the same comp-less, canon-less hand is not a surface round (the comp round looks like this): --update delivers it, and the decision page takes the roll record.
  {
    id: 'question-update-surface-shape-after-direction-roll', verb: 'serve-question', workspace: 'ctx-product-only', setup: (ws) => { saidYes(ws); write(ws, '.impeccable/questions/k1.state.json', JSON.stringify({ pid: 1, port: 1, url: 'http://127.0.0.1:1/' })); write(ws, 'payload.json', JSON.stringify(SURFACE_NO_COMPS)); }, env: env(), files: ['.impeccable/questions/roll.json', '.impeccable/questions/k1.next.json'],
    steps: [
      { verb: 'concept-seed', args: ['--scope', 'direction', '--mode', 'persuade', '--from', 'oracle-key-1'], env: degradedEnv() },
      { args: ['--update', '--key', 'k1', '--payload', 'payload.json'] },
    ],
  },
  { id: 'question-payload-no-options', verb: 'serve-question', workspace: 'ctx-empty', setup: (ws) => write(ws, 'payload.json', JSON.stringify({ title: 'no options' })), args: ['--payload', 'payload.json', '--no-open'], env: env(), files: ['.impeccable/questions/**'] },
];

export default cases;
