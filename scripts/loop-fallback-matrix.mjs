#!/usr/bin/env node
// Release-gate evaluation matrix asserting that connecting Impeccable to Loop never degrades Impeccable:
// every skill feature works without Loop, never drops locally created content, and prints one plain honest
// fallback line whenever Loop or the online server is unavailable, signed out, off, or mismatched.
//
// Scope: exercises the real `impeccable` CLI (storage, detect, loop status) and `impeccable mcp` protocol
// with Claude Code & Codex client profiles in per-cell isolated throwaway homes against a local fake
// account server. Full `loop connect` settings/hook wiring is covered by `crates/cli/tests/loop_connect.rs`.
//
// Dimensions:
//   8 features: critique, audit, polish, live, artifacts, journeys, asks, taste
//   8 setups:   no-account, pro-no-loop, pro-loop-running, loop-quit, loop-applications,
//               mcp-signed-out, server-down, version-skew
//   2 profiles: claude-code, codex
//   = 128 cells total.
//
// Usage:
//   node scripts/loop-fallback-matrix.mjs [--impeccable <path-to-impeccable-binary>] [--json]
//                                         [--report-only] [--require-system-app]
//                                         [--feature <f>] [--setup <s>] [--agent claude-code|codex]
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs';
import { createServer } from 'node:http';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

export const FEATURES = Object.freeze([
  'critique',
  'audit',
  'polish',
  'live',
  'artifacts',
  'journeys',
  'asks',
  'taste',
]);
export const SETUPS = Object.freeze([
  'no-account',
  'pro-no-loop',
  'pro-loop-running',
  'loop-quit',
  'loop-applications',
  'mcp-signed-out',
  'server-down',
  'version-skew',
]);
export const AGENTS = Object.freeze(['claude-code', 'codex']);

/**
 * Strip the documented YAML frontmatter (`---\n...\n---\n`) prepended by `critique-storage write` /
 * `audit-storage write` (`crates/context/src/critique_storage.rs`), returning the exact body text for
 * byte-complete preservation checks.
 */
export function stripReportFrontmatter(savedMarkdown) {
  const normalized = savedMarkdown.replace(/\r\n/g, '\n');
  if (!normalized.startsWith('---\n')) return normalized;
  const end = normalized.indexOf('\n---\n', 4);
  if (end < 0) return normalized;
  return normalized.slice(end + 5);
}

/**
 * Verify a saved report file preserves the complete supplied markdown body (not just a heading or single finding).
 */
export function savedReportMatchesBody(savedPath, expectedBody) {
  if (!savedPath || !existsSync(savedPath)) return false;
  const actual = stripReportFrontmatter(readFileSync(savedPath, 'utf8')).trim();
  return actual === expectedBody.trim();
}

/**
 * Validate `pro-no-loop / taste` under `impeccable_taste_beta: true` without `taste:read` scope:
 * must return a non-empty, non-RPC-error reply that neither loops on `npx impeccable login` nor silently crashes/swallows.
 */
export function isHonestTasteBetaFallback(res) {
  if (!res || res.timedOut || res.crashed || res.rpcError) return false;
  const text = res.text.trim();
  if (!text) return false;
  if (/Sign in again:\s*run\s+`?npx impeccable login`?/i.test(text)) return false;
  if (!res.isError) {
    return /"(rules|beta|empty|paused)"\s*:/.test(text);
  }
  return /taste|beta|scope|opt[- ]?in|settings/i.test(text);
}

/**
 * Validate `server-down` MCP fallback: must come from a live `impeccable mcp` reply (never a subprocess crash or
 * timeout) and clearly tell the caller Impeccable couldn't be reached / to try again.
 */
export function isHonestOfflineFallback(res) {
  if (!res || res.timedOut || res.crashed || !res.isError) return false;
  return /can['’]t be reached|couldn['’]t be reached|unavailable|offline|try again/i.test(res.text.trim());
}

/**
 * Validate `loop status --json` output for the `loop-applications` setup on macOS and non-macOS hosts.
 */
export function evaluateLoopApplicationsStatus({ status, stdout, platform, appInRoot, requireSystemApp }) {
  let parsed = {};
  try {
    parsed = JSON.parse(stdout || '{}');
  } catch {
    parsed = {};
  }
  if (platform !== 'darwin') {
    if (requireSystemApp) {
      return {
        ok: false,
        detail: '--require-system-app requires macOS with /Applications/Impeccable Loop.app',
      };
    }
    const ok =
      status === 1
      && parsed.ok === false
      && typeof parsed.error === 'string'
      && /macOS/i.test(parsed.error)
      && /--mcp-only/.test(parsed.error);
    return {
      ok,
      unobserved: 'non-macOS host; macOS /Applications discovery skipped (run on macOS or pass --require-system-app)',
      detail: ok
        ? 'non-macOS host returned honest macOS-only + --mcp-only fallback; '
        : `unexpected non-macOS loop status (exit ${status}): ${stdout.slice(0, 120)}`,
    };
  }
  if (appInRoot) {
    const ok = status === 0 && parsed.loop?.installed === true;
    return {
      ok,
      detail: ok
        ? '/Applications/Impeccable Loop.app detected; '
        : 'loop status missed /Applications/Impeccable Loop.app',
    };
  }
  if (requireSystemApp) {
    return {
      ok: false,
      detail: '--require-system-app set, but /Applications/Impeccable Loop.app is absent on this host',
    };
  }
  const ok = status === 0 && parsed.loop?.installed === false;
  return {
    ok,
    unobserved: 'host has no /Applications/Impeccable Loop.app; system /Applications discovery skipped (run on a macOS host with Loop in /Applications or pass --require-system-app)',
    detail: ok
      ? 'wrong-folder Loop (Downloads) reported not installed (system /Applications check skipped on this host); '
      : `unexpected loop status: ${stdout.slice(0, 100)}`,
  };
}

export function summarizeMatrix(cells) {
  const byFeature = Object.fromEntries(FEATURES.map((f) => [f, { passed: 0, failed: 0 }]));
  const bySetup = Object.fromEntries(SETUPS.map((s) => [s, { passed: 0, failed: 0 }]));
  const byAgent = Object.fromEntries(AGENTS.map((a) => [a, { passed: 0, failed: 0 }]));
  const noteSet = new Set();
  let passed = 0;
  let failed = 0;
  for (const c of cells) {
    if (c.unobserved) noteSet.add(c.unobserved);
    if (c.ok) {
      passed += 1;
      byFeature[c.feature].passed += 1;
      bySetup[c.setup].passed += 1;
      byAgent[c.agent].passed += 1;
    } else {
      failed += 1;
      byFeature[c.feature].failed += 1;
      bySetup[c.setup].failed += 1;
      byAgent[c.agent].failed += 1;
    }
  }
  return { total: cells.length, passed, failed, byFeature, bySetup, byAgent, notes: [...noteSet], cells: [...cells] };
}

export function formatMatrixReport(summary) {
  const lines = [
    `CLI/MCP Loop & Fallback Matrix: ${summary.passed}/${summary.total} passed (${summary.failed} failed)`,
    'Scope: real impeccable CLI + impeccable mcp client profiles (claude-code, codex-mcp-client) + agent Loop wiring.',
    '',
    'By setup:',
    ...SETUPS.map((s) => {
      const r = summary.bySetup[s];
      return `  ${s.padEnd(20)} ${String(r.passed).padStart(2)}/${r.passed + r.failed}${r.failed ? `  (${r.failed} FAIL)` : '  OK'}`;
    }),
    '',
    'By feature:',
    ...FEATURES.map((f) => {
      const r = summary.byFeature[f];
      return `  ${f.padEnd(20)} ${String(r.passed).padStart(2)}/${r.passed + r.failed}${r.failed ? `  (${r.failed} FAIL)` : '  OK'}`;
    }),
  ];
  if (summary.notes.length > 0) {
    lines.push('', 'Unobserved / host notes:');
    for (const n of summary.notes) lines.push(`  NOTE: ${n}`);
  }
  const failures = summary.cells.filter((c) => !c.ok);
  if (failures.length > 0) {
    lines.push('', 'Failures:');
    for (const f of failures) {
      lines.push(`  FAIL ${f.setup} / ${f.feature} / ${f.agent}${f.owner ? ` [${f.owner}]` : ''}: ${f.detail}`);
    }
  }
  return `${lines.join('\n')}\n`;
}

const SAMPLE_HTML = `<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Matrix App</title><style>body{font-family:sans-serif;color:#999;background:#fff;margin:24px}</style></head>
<body><h1>Matrix App</h1><button>Continue</button></body>
</html>
`;

// Minimal valid 1x1 PNG bytes for artifact.asset upload checks.
const SAMPLE_PNG = Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+X2dIAAAAASUVORK5CYII=',
  'base64',
);
const SAMPLE_PNG_SHA = createHash('sha256').update(SAMPLE_PNG).digest('hex');

const SAMPLE_CRITIQUE_BODY = `# Critique: Matrix App

## Findings

### F1. Low body contrast (P1)
- Body text uses #999 on #fff (2.85:1). Darken to #444 for 9.7:1 contrast.

### F2. Button lacks focus-visible ring (P2)
- Add a 2px focus-visible outline on Continue.
`;

const SAMPLE_AUDIT_BODY = `# Audit: Matrix App

## Findings

### F1. Missing main landmark (P1)
- Wrap page content in a \`<main>\` element.

### F2. Low contrast text (P2)
- Darken body copy to meet AA contrast.
`;

const CRITIQUE_META = {
  target: 'index.html',
  title: 'Matrix App',
  url: 'http://127.0.0.1:49754',
  pr: '',
  heuristics: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map((n) => ({ n, score: 2 })),
  total_score: 20,
  max_score: 40,
  na_heuristics: '',
  p0_count: 0,
  p1_count: 1,
  p2_count: 1,
  p3_count: 0,
};

const AUDIT_META = {
  target: 'index.html',
  title: 'Matrix App',
  url: 'http://127.0.0.1:49754',
  pr: '',
  total_score: 12,
  max_score: 20,
  p0_count: 0,
  p1_count: 1,
  p2_count: 1,
  p3_count: 0,
};

async function startFakeAccountServer(initial) {
  const mode = { ...initial };
  const uploads = { critiques: 0, assets: 0, artifacts: 0 };
  const storedAssets = new Map();
  const createdArtifacts = [];
  const receivedCritiques = [];
  let issuer = '';

  const readBody = (req) =>
    new Promise((resolveBody, reject) => {
      const chunks = [];
      req.on('data', (c) => chunks.push(c));
      req.once('error', reject);
      req.once('end', () => resolveBody(Buffer.concat(chunks)));
    });

  const json = (res, status, payload, headers = {}) => {
    const body = JSON.stringify(payload);
    res.writeHead(status, {
      'content-type': 'application/json',
      'content-length': String(Buffer.byteLength(body)),
      ...headers,
    });
    res.end(body);
  };

  const server = createServer(async (req, res) => {
    const u = new URL(req.url ?? '/', issuer || 'http://127.0.0.1');
    const path = u.pathname;
    if (path === '/.well-known/oauth-authorization-server') {
      return json(res, 200, {
        issuer,
        authorization_endpoint: `${issuer}/app/oauth/authorize`,
        token_endpoint: `${issuer}/oauth/token`,
        scopes_supported: [
          'account:read', 'rules:read', 'setup:write', 'critiques:write', 'design:read', 'design:write',
          'needs-you:read', 'needs-you:write', 'artifacts:write', 'journeys:start',
          'personas:read', 'personas:write', 'taste:read', 'taste:write',
        ],
        impeccable_cli_mcp: true,
        impeccable_sign_in_offered: true,
        impeccable_sign_in_open: true,
        impeccable_critique_uploads: true,
        impeccable_taste_beta: mode.tasteBetaWithoutScope,
      });
    }
    if (path === '/oauth/token') {
      if (mode.authStatus === 401) return json(res, 401, { error: 'invalid_grant' });
      return json(res, 200, {
        access_token: 'matrix-access-token',
        refresh_token: 'matrix-refresh-token',
        token_type: 'Bearer',
        expires_in: 3600,
        sub: MATRIX_SUBJECT,
        scope: mode.tasteBetaWithoutScope
          ? 'account:read rules:read critiques:write needs-you:read needs-you:write artifacts:write journeys:start personas:read'
          : 'account:read rules:read critiques:write needs-you:read needs-you:write artifacts:write journeys:start personas:read taste:read taste:write',
      });
    }
    if (path === '/cli/v1/critiques' && req.method === 'POST') {
      if (mode.authStatus === 401) return json(res, 401, { error: 'unauthorized' });
      if (mode.critiqueStatus === 'slow') {
        await new Promise((r) => setTimeout(r, 2500));
        return json(res, 504, { error: 'timeout' });
      }
      if (mode.critiqueStatus === 500) return json(res, 500, { error: 'server_error' });
      if (mode.critiqueStatus === 400) return json(res, 400, { error: 'invalid_request', field: 'counts' });
      const raw = await readBody(req);
      try {
        receivedCritiques.push(JSON.parse(raw.toString('utf8')));
      } catch {
        return json(res, 400, { error: 'invalid_json' });
      }
      uploads.critiques += 1;
      return json(res, 200, {
        outcome: 'recorded',
        url: `${mode.artifactHost}/app/-/critiques?report=0000000000000001`,
      });
    }
    if (path === '/api/artifacts/asset' && req.method === 'PUT') {
      const bytes = await readBody(req);
      const actualSha = createHash('sha256').update(bytes).digest('hex');
      const expectedSha = u.searchParams.get('sha');
      if (expectedSha && expectedSha !== actualSha) {
        return json(res, 400, { error: 'sha_mismatch' });
      }
      storedAssets.set(actualSha, bytes);
      uploads.assets += 1;
      res.writeHead(200, { 'content-type': 'application/json', 'content-length': '2' });
      res.end('{}');
      return;
    }
    if (path === '/mcp' && req.method === 'POST') {
      if (mode.authStatus === 401) {
        return json(
          res,
          401,
          { error: 'invalid_token' },
          { 'WWW-Authenticate': 'Bearer error="invalid_token"' },
        );
      }
      if (mode.mcpStatus === 'slow') {
        await new Promise((r) => setTimeout(r, 2000));
        return json(res, 503, { error: 'unavailable' });
      }
      if (mode.mcpStatus === 500) return json(res, 500, { error: 'server_error' });
      const raw = await readBody(req);
      const rpc = JSON.parse(raw.toString('utf8'));
      if (!('id' in rpc)) {
        res.writeHead(202);
        res.end();
        return;
      }
      const ok = (result) => json(res, 200, { jsonrpc: '2.0', id: rpc.id, result });
      const toolOk = (payload) => ok({ content: [{ type: 'text', text: JSON.stringify(payload) }] });
      const toolErr = (text, kind) =>
        ok({ isError: true, content: [{ type: 'text', text }], structuredContent: { kind } });

      if (rpc.method === 'initialize') {
        return ok({
          protocolVersion: '2025-06-18',
          serverInfo: { name: 'Impeccable', version: mode.versionSkewExtraFields ? '2.0.0-matrix' : '1.0.0' },
          capabilities: { tools: {} },
          instructions: 'Withdraw moot cards with loop.withdraw + reason; never on timeout.',
          ...(mode.versionSkewExtraFields ? { futureField: { v: 2 } } : {}),
        });
      }
      if (rpc.method === 'tools/list') {
        const tools = [
          {
            name: 'artifact.asset',
            description: 'Reserve asset',
            inputSchema: {
              type: 'object',
              properties: {
                sha256: { type: 'string' },
                bytes: { type: 'integer' },
                contentType: { type: 'string' },
              },
              required: ['sha256', 'bytes', 'contentType'],
            },
          },
          {
            name: 'artifact.create',
            description: 'Create artifact',
            inputSchema: {
              type: 'object',
              properties: { title: { type: 'string' }, files: { type: 'array' } },
              required: ['title', 'files'],
            },
          },
          {
            name: 'artifact.send',
            description: 'Send artifact',
            inputSchema: {
              type: 'object',
              properties: { id: { type: 'string' }, ask: { type: 'string' }, from: { type: 'string' } },
              required: ['id', 'ask', 'from'],
            },
          },
          {
            name: 'loop.post',
            description: 'Post card',
            inputSchema: { type: 'object', properties: { title: { type: 'string' } }, required: ['title'] },
          },
          {
            name: 'loop.withdraw',
            description: 'Withdraw card',
            inputSchema: {
              type: 'object',
              properties: { id: { type: 'string' }, reason: { type: 'string' } },
              required: ['id', 'reason'],
            },
          },
          { name: 'persona.list', description: 'List personas', inputSchema: { type: 'object', properties: {} } },
          {
            name: 'journey.start',
            description: 'Start journey',
            inputSchema: {
              type: 'object',
              properties: { url: { type: 'string' }, task: { type: 'string' } },
              required: ['url', 'task'],
            },
          },
          {
            name: 'taste.get',
            description: 'Read taste',
            inputSchema: { type: 'object', properties: { focus: { type: 'string' } } },
          },
        ];
        return ok({ tools });
      }
      if (rpc.method === 'tools/call') {
        const name = String(rpc.params?.name ?? '');
        const args = rpc.params?.arguments ?? {};
        if (name === 'artifact.asset') {
          const sha = String(args.sha256 ?? '');
          if (storedAssets.has(sha)) return toolOk({ key: sha, exists: true });
          return toolOk({
            key: sha,
            upload: {
              url: `${issuer}/api/artifacts/asset?sha=${sha}`,
              expiresAt: new Date(Date.now() + 300_000).toISOString(),
            },
          });
        }
        if (name === 'artifact.create') {
          uploads.artifacts += 1;
          createdArtifacts.push({
            title: String(args.title ?? ''),
            files: Array.isArray(args.files) ? args.files : [],
          });
          return toolOk({
            id: '01a27600-0000-7000-8000-000000000001',
            version: 1,
            url: `${mode.artifactHost}/app/-/artifacts/01a27600-0000-7000-8000-000000000001`,
          });
        }
        if (name === 'artifact.send') {
          return toolOk({
            sent: 'choose',
            id: '01a27600-0000-7000-8000-000000000002',
            workspace: '-',
            loop: { connected: mode.loopConnected },
          });
        }
        if (name === 'loop.post') {
          return toolOk({
            id: '01a27600-0000-7000-8000-000000000003',
            state: 'open',
            loop: { connected: mode.loopConnected },
            ...(mode.versionSkewExtraFields ? { futureCardField: true } : {}),
          });
        }
        if (name === 'loop.withdraw') {
          if ('why' in args) {
            return toolErr("arguments: holds a field it doesn't take; use only id, reason, from, all_sessions", 'invalid');
          }
          return toolOk({ id: String(args.id ?? ''), state: 'closed' });
        }
        if (name === 'persona.list') {
          return toolOk({ people: [], defaults: ['default:maya', 'default:mateo'] });
        }
        if (name === 'journey.start') {
          if (!mode.extensionOnline) {
            return toolErr(
              JSON.stringify({
                error: 'no-extension',
                next: 'Install the Impeccable Chrome extension, click Impeccable in Chrome’s toolbar, open Journeys, press Sign in with Pro, then ask again.',
              }),
              'no-extension',
            );
          }
          return toolOk({ outingId: '01a27600-0000-7000-8000-000000000004', state: 'started' });
        }
        if (name === 'taste.get') {
          if (mode.tasteBetaWithoutScope) {
            return json(
              res,
              403,
              { error: 'insufficient_scope', message: 'Reconnect Impeccable and allow Read your taste.' },
              { 'WWW-Authenticate': 'Bearer error="insufficient_scope", scope="taste:read"' },
            );
          }
          return toolOk({
            rules: ['Keep layouts calm and clear.'],
            rev: 'matrix1',
            say: 'Applied your taste: <the rule>',
          });
        }
      }
      return json(res, 200, { jsonrpc: '2.0', id: rpc.id, error: { code: -32601, message: 'Method not found' } });
    }
    res.writeHead(404);
    res.end();
  });

  await new Promise((resolveListen) => server.listen(0, '127.0.0.1', resolveListen));
  const addr = server.address();
  const port = typeof addr === 'object' && addr ? addr.port : 0;
  issuer = `http://127.0.0.1:${port}`;
  return {
    issuer,
    mode,
    uploads,
    storedAssets,
    createdArtifacts,
    receivedCritiques,
    reset() {
      uploads.critiques = 0;
      uploads.assets = 0;
      uploads.artifacts = 0;
      storedAssets.clear();
      createdArtifacts.length = 0;
      receivedCritiques.length = 0;
    },
    close: () => new Promise((resolveClose) => server.close(() => resolveClose())),
  };
}

function accountDir(impeccableHome, issuer) {
  const digest = createHash('sha256').update(issuer).digest('hex').slice(0, 16);
  return join(impeccableHome, 'account', digest);
}

const MATRIX_SUBJECT = 'matrix-user-1';

export function seedSignedInHome(impeccableHome, issuer, opts) {
  const dir = accountDir(impeccableHome, issuer);
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const scopes = [
    'account:read', 'rules:read', 'setup:write', 'critiques:write', 'design:read', 'design:write',
    'needs-you:read', 'needs-you:write', 'artifacts:write', 'journeys:start', 'personas:read',
    ...(opts.withTasteScope ? ['taste:read', 'taste:write'] : []),
  ];
  const nowSec = Math.floor(Date.now() / 1000);
  writeFileSync(join(dir, 'state.json'), JSON.stringify({
    schema: 1,
    issuer,
    generation: 1,
    signed_in: true,
    backend: 'file',
    token_endpoint: `${issuer}/oauth/token`,
    revocation_endpoint: `${issuer}/oauth/revoke`,
    login: 1,
    subject: MATRIX_SUBJECT,
    signed_out_at: 0,
    foundations: true,
    taste: opts.withTasteScope,
    scopes,
  }), { mode: 0o600 });
  writeFileSync(join(dir, 'credentials.json'), JSON.stringify({
    generation: 1,
    access_token: 'matrix-access-token',
    refresh_token: 'matrix-refresh-token',
    access_expires_at: nowSec + 3600,
  }), { mode: 0o600 });
  writeFileSync(join(dir, 'uploads.json'), JSON.stringify({
    subject: MATRIX_SUBJECT,
    on: opts.critiquesUploadOn ? ['setup', 'critiques'] : ['setup'],
  }), { mode: 0o600 });
  writeFileSync(join(dir, 'sign-in-open'), `1 ${nowSec + 86_400}\n`, { mode: 0o600 });
  writeFileSync(join(dir, 'critique-uploads-offered'), `1 ${nowSec + 300}\n`, { mode: 0o600 });
}

function writeFakeLoopBundle(appsDir, version) {
  const app = join(appsDir, 'Impeccable Loop.app');
  const macos = join(app, 'Contents', 'MacOS');
  mkdirSync(macos, { recursive: true });
  writeFileSync(join(app, 'Contents', 'Info.plist'), `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Impeccable</string>
<key>CFBundleShortVersionString</key><string>${version}</string>
</dict></plist>
`);
  writeFileSync(join(macos, 'Impeccable'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
  writeFileSync(join(macos, 'loop-hook'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
  return app;
}

function runMcpCalls(binary, cwd, env, agent, calls, timeoutMs = 10_000) {
  return new Promise((resolveRun) => {
    const child = spawn(binary, ['mcp'], { cwd, env, stdio: ['pipe', 'pipe', 'pipe'] });
    const stderr = [];
    let exited = false;
    let exitError = null;
    const pending = new Map();

    const settlePending = (reason) => {
      exited = true;
      if (!exitError) exitError = reason;
      for (const [id, fn] of pending) {
        pending.delete(id);
        fn({ __crashed: true, error: { message: reason } });
      }
    };

    child.stderr.on('data', (d) => stderr.push(d.toString('utf8')));
    child.on('error', (e) => {
      stderr.push(`spawn-error: ${e.message}`);
      settlePending(`mcp subprocess error: ${e.message}`);
    });
    child.stdin.on('error', (e) => {
      stderr.push(`stdin-error: ${e.message}`);
      settlePending(`mcp stdin error: ${e.message}`);
    });
    child.once('close', (code, signal) => {
      settlePending(`mcp exited early (code=${code ?? 'null'} signal=${signal ?? 'null'})`);
    });

    const rl = createInterface({ input: child.stdout });
    rl.on('line', (line) => {
      if (!line.trim()) return;
      try {
        const msg = JSON.parse(line);
        const id = msg.id;
        if (typeof id === 'number' && pending.has(id)) {
          const fn = pending.get(id);
          pending.delete(id);
          fn(msg);
        }
      } catch {
        stderr.push(`bad-json: ${line}`);
      }
    });

    const safeWrite = (payload) => {
      if (exited || !child.stdin.writable) return false;
      try {
        child.stdin.write(payload);
        return true;
      } catch (e) {
        settlePending(`mcp write error: ${e instanceof Error ? e.message : String(e)}`);
        return false;
      }
    };

    let nextId = 1;
    const rpc = (method, params) =>
      new Promise((res) => {
        if (exited) return res({ __crashed: true, error: { message: exitError ?? 'mcp exited early' } });
        const id = nextId++;
        const timer = setTimeout(() => {
          pending.delete(id);
          res(null);
        }, timeoutMs);
        pending.set(id, (msg) => {
          clearTimeout(timer);
          res(msg);
        });
        if (!safeWrite(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`)) {
          clearTimeout(timer);
          pending.delete(id);
          res({ __crashed: true, error: { message: exitError ?? 'mcp stdin closed' } });
        }
      });

    (async () => {
      const clientName = agent === 'claude-code' ? 'claude-code' : 'codex-mcp-client';
      const init = await rpc('initialize', {
        protocolVersion: '2025-06-18',
        capabilities: {},
        clientInfo: { name: clientName, version: '1.0.0' },
      });
      const initResult = init?.result;
      const initValid = Boolean(
        init
        && !init.error
        && initResult
        && typeof initResult.serverInfo?.name === 'string'
        && initResult.serverInfo.name.length > 0
        && initResult.capabilities
        && typeof initResult.capabilities === 'object',
      );
      const initInstructions = String(initResult?.instructions ?? '');
      const results = [];
      if (!initValid) {
        const initMsg = !init
          ? 'initialize timed out'
          : init.error
            ? `initialize failed: ${String(init.error.message ?? 'rpc error')}`
            : 'initialize reply missing required serverInfo/capabilities';
        for (let i = 0; i < calls.length; i += 1) {
          results.push({
            ok: false,
            timedOut: !init,
            ...(init?.__crashed ? { crashed: true } : {}),
            text: initMsg,
            isError: true,
            rpcError: initMsg,
          });
        }
      } else {
        safeWrite(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized', params: {} })}\n`);
        for (const c of calls) {
          const reply = await rpc('tools/call', c);
          if (!reply) {
            results.push({ ok: false, timedOut: true, text: 'timed out', isError: true });
            continue;
          }
          const err = reply.error;
          if (err) {
            results.push({
              ok: false,
              timedOut: false,
              ...(reply.__crashed ? { crashed: true } : {}),
              text: String(err.message ?? 'rpc error'),
              isError: true,
              rpcError: String(err.message ?? ''),
            });
            continue;
          }
          const r = reply.result;
          const text = r?.content?.[0]?.text ?? '';
          results.push({ ok: !r?.isError, timedOut: false, text, isError: Boolean(r?.isError), initInstructions });
        }
      }
      if (!exited && child.stdin.writable) {
        try { child.stdin.end(); } catch { /* ignore */ }
      }
      if (!exited) {
        await new Promise((r) => {
          const killTimer = setTimeout(() => {
            try { child.kill('SIGKILL'); } catch { /* ignore */ }
            r();
          }, 2000);
          child.once('close', () => { clearTimeout(killTimer); r(); });
        });
      }
      rl.close();
      resolveRun({ initInstructions, results, stderr: stderr.join('') });
    })();
  });
}

function probeEngineVersion(binary) {
  const probe = spawnSync(binary, ['engine-probe'], { encoding: 'utf8', timeout: 5_000 });
  if (probe.status !== 0) return null;
  const match = /^impeccable-engine\s+(\S+)$/.exec((probe.stdout || '').trim());
  return match ? match[1] : null;
}

export function findImpeccableBinary(explicit, expectedVersion) {
  const exe = process.platform === 'win32' ? 'impeccable.exe' : 'impeccable';
  const osName = process.platform === 'win32' ? 'windows' : process.platform;
  const verify = (candidate, source) => {
    if (!expectedVersion) return candidate;
    const actual = probeEngineVersion(candidate);
    if (actual !== expectedVersion) {
      throw new Error(
        `${source} (${candidate}) reports engine version ${actual ?? '(unknown)'}, expected ${expectedVersion}.`,
      );
    }
    return candidate;
  };
  if (explicit) {
    const p = resolve(explicit);
    if (!existsSync(p)) throw new Error(`--impeccable binary not found: ${p}`);
    return verify(p, '--impeccable binary');
  }
  const fromEnv = process.env.IMPECCABLE_BIN?.trim();
  if (fromEnv) {
    const p = resolve(fromEnv);
    if (!existsSync(p)) throw new Error(`IMPECCABLE_BIN binary not found: ${p}`);
    return verify(p, 'IMPECCABLE_BIN');
  }
  const candidates = [
    join(REPO_ROOT, 'target', 'release', exe),
    join(REPO_ROOT, 'skill', 'scripts', 'bin', `${osName}-${process.arch}`, exe),
  ];
  const binRoot = join(homedir(), '.impeccable', 'bin');
  if (existsSync(binRoot)) {
    if (expectedVersion) {
      candidates.push(join(binRoot, expectedVersion, exe));
    }
    const versions = readdirSync(binRoot)
      .filter((d) => /^\d+\.\d+\.\d+$/.test(d))
      .sort((a, b) => a.localeCompare(b, undefined, { numeric: true }));
    for (let i = versions.length - 1; i >= 0; i -= 1) {
      candidates.push(join(binRoot, versions[i], exe));
    }
  }
  const seen = new Set();
  let mismatchNote = '';
  for (const candidate of candidates) {
    if (seen.has(candidate)) continue;
    seen.add(candidate);
    if (!existsSync(candidate) || !statSync(candidate).isFile()) continue;
    if (!expectedVersion) return candidate;
    const actual = probeEngineVersion(candidate);
    if (actual === expectedVersion) return candidate;
    if (!mismatchNote) mismatchNote = ` (found ${candidate} at ${actual ?? 'unknown'}, need ${expectedVersion})`;
  }
  throw new Error(
    `No impeccable engine binary found${mismatchNote}; pass --impeccable <path>, set IMPECCABLE_BIN, or build with \`cargo build --release -p impeccable\`.`,
  );
}

function runCli(binary, args, cwd, env, timeoutMs = 10_000) {
  return new Promise((resolveRun) => {
    // Non-TTY stdin: an agent shell MUST NEVER hang waiting for interactive [y/N].
    // Async spawn (never spawnSync) so our in-process fake HTTP server keeps answering requests.
    const child = spawn(binary, args, { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] });
    const out = [];
    const err = [];
    let timedOut = false;
    child.stdout.on('data', (d) => out.push(d.toString('utf8')));
    child.stderr.on('data', (d) => err.push(d.toString('utf8')));
    const timer = setTimeout(() => {
      timedOut = true;
      child.kill('SIGTERM');
      setTimeout(() => child.kill('SIGKILL'), 500);
    }, timeoutMs);
    child.once('close', (status, signal) => {
      clearTimeout(timer);
      resolveRun({ status, signal, stdout: out.join(''), stderr: err.join(''), timedOut });
    });
    child.once('error', (e) => {
      clearTimeout(timer);
      resolveRun({ status: null, signal: null, stdout: out.join(''), stderr: `${err.join('')}\n${e.message}`, timedOut });
    });
  });
}

function createIsolatedCellWorkspace(setup, agent, issuer, serverMode) {
  const base = mkdtempSync(join(tmpdir(), `impeccable-loop-matrix-${setup}-${agent}-`));
  const home = join(base, 'home');
  const impHome = join(home, '.impeccable');
  const work = join(base, 'app');
  mkdirSync(home, { recursive: true });
  mkdirSync(impHome, { recursive: true });
  mkdirSync(work, { recursive: true });
  // Create the specific agent config directory so CLI agent-discovery/wiring paths differ per agent profile.
  if (agent === 'claude-code') {
    mkdirSync(join(home, '.claude'), { recursive: true });
  } else {
    mkdirSync(join(home, '.codex'), { recursive: true });
  }
  writeFileSync(join(work, 'index.html'), SAMPLE_HTML);
  writeFileSync(join(work, 'preview.png'), SAMPLE_PNG);
  writeFileSync(join(base, 'critique-body.md'), SAMPLE_CRITIQUE_BODY);
  writeFileSync(join(base, 'critique-meta.json'), JSON.stringify(CRITIQUE_META));
  writeFileSync(join(base, 'audit-body.md'), SAMPLE_AUDIT_BODY);
  writeFileSync(join(base, 'audit-meta.json'), JSON.stringify(AUDIT_META));
  const env = {
    PATH: process.env.PATH ?? '/usr/bin:/bin',
    HOME: home,
    IMPECCABLE_HOME: impHome,
    IMPECCABLE_ACCOUNT_URL: issuer,
    IMPECCABLE_CREDENTIAL_STORE: 'file',
    IMPECCABLE_NO_BROWSER: '1',
    CLAUDE_CONFIG_DIR: join(home, '.claude'),
    CODEX_HOME: join(home, '.codex'),
    GIT_CONFIG_NOSYSTEM: '1',
    GIT_CONFIG_GLOBAL: process.platform === 'win32' ? 'NUL' : '/dev/null',
  };
  const gitInit = spawnSync('git', ['init', '-q', '--template='], {
    cwd: work,
    env: {
      PATH: env.PATH,
      HOME: env.HOME,
      GIT_CONFIG_NOSYSTEM: env.GIT_CONFIG_NOSYSTEM,
      GIT_CONFIG_GLOBAL: env.GIT_CONFIG_GLOBAL,
    },
  });
  if (gitInit.status !== 0) {
    throw new Error(`git init failed in isolated cell workspace: ${(gitInit.stderr || '').toString('utf8').trim()}`);
  }

  if (setup !== 'no-account') {
    seedSignedInHome(impHome, issuer, {
      critiquesUploadOn: setup !== 'loop-quit',
      withTasteScope: !serverMode.tasteBetaWithoutScope,
    });
  }
  if (setup === 'pro-loop-running' || setup === 'loop-quit') {
    writeFakeLoopBundle(join(home, 'Applications'), '0.3.0');
  } else if (setup === 'loop-applications') {
    writeFakeLoopBundle(join(home, 'Downloads'), '0.3.0');
  } else if (setup === 'version-skew') {
    writeFakeLoopBundle(join(home, 'Applications'), '0.2.9');
  }

  return { base, home, impHome, work, env, cleanup: () => rmSync(base, { recursive: true, force: true }) };
}

async function evaluateSetup(binary, setup, features, agents, requireSystemApp) {
  const serverMode = {
    loopConnected: setup === 'pro-loop-running' || setup === 'version-skew',
    authStatus: setup === 'mcp-signed-out' ? 401 : 200,
    critiqueStatus: setup === 'server-down' ? 500 : 200,
    mcpStatus: setup === 'server-down' ? 500 : 200,
    tasteBetaWithoutScope: setup === 'pro-no-loop',
    artifactHost: 'https://app.impeccable.style',
    extensionOnline: setup === 'pro-loop-running',
    versionSkewExtraFields: setup === 'version-skew',
  };
  const fake = await startFakeAccountServer(serverMode);
  const issuer = setup === 'server-down' ? 'http://127.0.0.1:1' : fake.issuer;
  const serverExpectedUp =
    setup === 'pro-no-loop'
    || setup === 'pro-loop-running'
    || setup === 'loop-quit'
    || setup === 'loop-applications'
    || setup === 'version-skew';
  const results = [];

  try {
    for (const agent of agents) {
      for (const feature of features) {
        // Fresh home, workdir, and fake server state per cell so no credentials, markers, snapshots, or assets leak.
        fake.reset();
        const cell = createIsolatedCellWorkspace(setup, agent, issuer, serverMode);
        const { base, work, env } = cell;
        try {
          if (feature === 'critique' || feature === 'audit') {
            const verb = feature === 'critique' ? 'critique-storage' : 'audit-storage';
            const expectedBody = feature === 'critique' ? SAMPLE_CRITIQUE_BODY : SAMPLE_AUDIT_BODY;
            const bodyFile = join(base, feature === 'critique' ? 'critique-body.md' : 'audit-body.md');
            const metaFile = join(base, feature === 'critique' ? 'critique-meta.json' : 'audit-meta.json');
            const res = await runCli(binary, [verb, 'write', 'index.html', bodyFile, '--meta', metaFile], work, env);
            const timedOut = res.timedOut;
            const stdout = res.stdout;
            const stderr = res.stderr;
            const combined = `${stdout}\n${stderr}`.trim();
            const savedPath = stdout.split('\n').map((l) => l.trim()).find((l) => l.endsWith('.md') && existsSync(l));
            const preserved = savedReportMatchesBody(savedPath, expectedBody);
            let honest = true;
            let detail = 'complete local report preserved';
            let owner;

            const notices = combined.split('\n').map((l) => l.trim()).filter((l) => l && l !== savedPath).join(' | ');
            if (timedOut) {
              honest = false;
              detail = `${verb} write hung (likely interactive prompt in agent shell)`;
              owner = 'cli';
            } else if (!preserved) {
              detail = `local ${feature} file missing or truncated (exit ${res.status}): ${combined.slice(0, 260)}`;
              owner = 'cli';
            } else if (setup === 'no-account') {
              honest = fake.uploads.critiques === 0;
              detail = honest ? 'complete local report preserved cleanly with no account' : 'unexpected upload attempted while signed out';
            } else if (setup === 'loop-quit') {
              // Uploads intentionally off for this setup: BOTH the 1st save and a repeat save must preserve the full body
              // and print an honest uploads-off line, never dropping silently after a daily marker.
              const res2 = await runCli(binary, [verb, 'write', 'index.html', bodyFile, '--meta', metaFile], work, env);
              const combined2 = `${res2.stdout}\n${res2.stderr}`.trim();
              const savedPath2 = res2.stdout.split('\n').map((l) => l.trim()).find((l) => l.endsWith('.md') && existsSync(l));
              const preserved2 = savedReportMatchesBody(savedPath2, expectedBody);
              const firstHonest = /Not sent to Impeccable|Not saved to Impeccable/i.test(combined);
              const secondHonest = /Not sent to Impeccable|Not saved to Impeccable/i.test(combined2);
              honest = preserved2 && firstHonest && secondHonest && fake.uploads.critiques === 0;
              detail = honest
                ? '1st and 2nd full local reports preserved + honest uploads-off line each time'
                : !preserved2
                  ? `2nd ${feature} save missing or truncated`
                  : 'uploads off: silently skipped online upload with no line on repeat save (daily marker)';
              if (!honest) owner = 'cli';
            } else if (setup === 'mcp-signed-out' || setup === 'server-down') {
              honest =
                /Not saved to Impeccable:/i.test(combined)
                && !/update with npx impeccable update/i.test(combined)
                && fake.uploads.critiques === 0;
              detail = honest ? 'complete local report preserved + honest fallback line' : `missing/misleading fallback line: ${notices || '(empty)'}`;
              if (!honest) owner = 'cli';
            } else if (serverExpectedUp) {
              const uploadedBody = String(fake.receivedCritiques[0]?.body ?? '').trim();
              const uploadComplete = fake.uploads.critiques === 1 && uploadedBody === expectedBody.trim();
              const urlOk = /Saved to Impeccable:\s*https:\/\/app\.impeccable\.style\//i.test(combined);
              honest = uploadComplete && urlOk;
              detail = honest
                ? 'full report preserved locally and uploaded intact to app host'
                : !uploadComplete
                  ? `critique upload missing or truncated (count=${fake.uploads.critiques})`
                  : `expected Saved to Impeccable on app host, got: ${notices || '(empty)'}`;
              if (!honest) owner = 'cli';
            }

            results.push({
              feature,
              setup,
              agent,
              ok: preserved && honest,
              contentPreserved: preserved,
              honestFallback: honest,
              detail,
              ...(owner ? { owner } : {}),
            });
            continue;
          }

          if (feature === 'polish') {
            // Polish reads back its own freshly saved critique snapshot locally regardless of Loop/server state.
            const seed = await runCli(binary, ['critique-storage', 'write', 'index.html', join(base, 'critique-body.md'), '--meta', join(base, 'critique-meta.json')], work, env);
            const trend = await runCli(binary, ['critique-storage', 'trend', 'index.html', '5'], work, env);
            let entries = [];
            try { entries = JSON.parse(trend.stdout || '[]'); } catch { entries = []; }
            const preserved = seed.status === 0 && trend.status === 0 && Array.isArray(entries) && entries.length === 1;
            results.push({
              feature,
              setup,
              agent,
              ok: preserved,
              contentPreserved: preserved,
              honestFallback: true,
              detail: preserved
                ? 'fresh local trend snapshot readable (1 snapshot)'
                : `polish trend read failed (exit ${trend.status}, count=${entries.length}): ${(trend.stderr || trend.stdout).slice(0, 140)}`,
              ...(preserved ? {} : { owner: 'cli' }),
            });
            continue;
          }

          if (feature === 'live') {
            // Deterministic local scan must always return structured findings without needing Loop or server.
            const det = await runCli(binary, ['detect', '--json', 'index.html'], work, env);
            let parsed = null;
            try { parsed = JSON.parse(det.stdout || ''); } catch { parsed = null; }
            const hasFindings =
              det.status === 2
              && Array.isArray(parsed)
              && parsed.some((f) => f && f.antipattern === 'low-contrast' && typeof f.file === 'string');
            results.push({
              feature,
              setup,
              agent,
              ok: hasFindings,
              contentPreserved: hasFindings,
              honestFallback: true,
              detail: hasFindings
                ? `local detect returned structured findings (${parsed.length}, exit ${det.status})`
                : `detect missing expected low-contrast finding (exit ${det.status}): ${(det.stderr || det.stdout).slice(0, 140)}`,
              ...(hasFindings ? {} : { owner: 'cli' }),
            });
            continue;
          }

          if (feature === 'artifacts') {
            const run = await runMcpCalls(binary, work, env, agent, [
              { name: 'artifact.asset', arguments: { path: 'preview.png' } },
              { name: 'artifact.create', arguments: { title: 'Matrix Hero', files: [{ path: 'index.html', text: '<h1>Hero</h1>' }] } },
            ]);
            const localIntact = existsSync(join(work, 'preview.png')) && Buffer.compare(readFileSync(join(work, 'preview.png')), SAMPLE_PNG) === 0;
            const [assetRes, createRes] = run.results;
            let honest = true;
            let detail = '';
            let owner;

            const isSignInFallback = (res) =>
              Boolean(res && !res.timedOut && !res.crashed && res.isError && !res.rpcError && /Sign in|impeccable login/i.test(res.text));

            if (assetRes?.timedOut || createRes?.timedOut) {
              honest = false;
              detail = 'artifact MCP call timed out / hung';
              owner = 'cli';
            } else if (setup === 'no-account' || setup === 'mcp-signed-out') {
              honest =
                isSignInFallback(assetRes)
                && isSignInFallback(createRes)
                && fake.uploads.assets === 0
                && fake.uploads.artifacts === 0;
              detail = honest
                ? 'local asset intact + plain sign-in line on both asset and create'
                : `unexpected signed-out answer: asset=${assetRes?.text.slice(0, 80)} create=${createRes?.text.slice(0, 80)}`;
              if (!honest) owner = 'cli';
            } else if (setup === 'server-down') {
              honest =
                isHonestOfflineFallback(assetRes)
                && isHonestOfflineFallback(createRes)
                && fake.uploads.assets === 0
                && fake.uploads.artifacts === 0;
              detail = honest
                ? 'local asset intact + plain offline/error line on both asset and create'
                : `missing offline error line (or subprocess crash): asset=${assetRes?.text.slice(0, 80)} create=${createRes?.text.slice(0, 80)}`;
              if (!honest) owner = 'cli';
            } else {
              const uploadedPng = fake.storedAssets.get(SAMPLE_PNG_SHA);
              const pngBytesMatch = fake.uploads.assets === 1 && Boolean(uploadedPng && Buffer.compare(uploadedPng, SAMPLE_PNG) === 0);
              const art = fake.createdArtifacts[0];
              const artifactFilesMatch =
                fake.uploads.artifacts === 1
                && art?.title === 'Matrix Hero'
                && art.files.some((f) => f.path === 'index.html' && f.text === '<h1>Hero</h1>');
              const urlMatch = Boolean(createRes?.ok && /"url":"https:\/\/app\.impeccable\.style\/app\/-\/artifacts\//.test(createRes.text));
              honest = Boolean(assetRes?.ok && pngBytesMatch && artifactFilesMatch && urlMatch);
              detail = honest
                ? 'PNG bytes verified + artifact files verified + app-host URL returned'
                : `artifact verification failed: pngMatch=${pngBytesMatch} filesMatch=${artifactFilesMatch} urlMatch=${urlMatch} asset=${assetRes?.text.slice(0, 80)} create=${createRes?.text.slice(0, 80)}`;
              if (!honest) owner = 'studio';
            }
            results.push({
              feature,
              setup,
              agent,
              ok: localIntact && honest,
              contentPreserved: localIntact,
              honestFallback: honest,
              detail,
              ...(owner ? { owner } : {}),
            });
            continue;
          }

          if (feature === 'journeys') {
            const run = await runMcpCalls(binary, work, env, agent, [
              { name: 'persona.list', arguments: {} },
              { name: 'journey.start', arguments: { url: 'http://127.0.0.1:49754', task: 'Check contrast' } },
            ]);
            const [listRes, startRes] = run.results;
            let honest = true;
            let detail = '';
            let owner;
            const isSignInFallback = (res) =>
              Boolean(res && !res.timedOut && !res.crashed && res.isError && !res.rpcError && /Sign in|impeccable login/i.test(res.text));
            if (listRes?.timedOut || startRes?.timedOut) {
              honest = false;
              detail = 'journey MCP call timed out';
              owner = 'studio';
            } else if (setup === 'no-account' || setup === 'mcp-signed-out') {
              honest = isSignInFallback(listRes) && isSignInFallback(startRes);
              detail = honest
                ? 'plain sign-in guidance returned on both persona.list and journey.start'
                : `unexpected answer: list=${listRes?.text.slice(0, 80)} start=${startRes?.text.slice(0, 80)}`;
            } else if (setup === 'server-down') {
              honest = isHonestOfflineFallback(listRes) && isHonestOfflineFallback(startRes);
              detail = honest
                ? 'plain server-down error returned on both persona.list and journey.start'
                : `missing error line (or subprocess crash): list=${listRes?.text.slice(0, 80)} start=${startRes?.text.slice(0, 80)}`;
            } else if (setup === 'pro-loop-running') {
              honest = Boolean(listRes?.ok && startRes?.ok);
              detail = honest ? 'persona.list + journey.start succeeded' : `failed: list=${listRes?.text.slice(0, 80)} start=${startRes?.text.slice(0, 80)}`;
              if (!honest) owner = 'studio';
            } else {
              honest = Boolean(listRes?.ok && startRes?.isError && !startRes.rpcError && /no-extension|Chrome extension/i.test(startRes.text));
              detail = honest ? 'honest Chrome extension guidance returned' : `unexpected journey fallback: ${startRes?.text.slice(0, 140)}`;
              if (!honest) owner = 'extension';
            }
            results.push({
              feature,
              setup,
              agent,
              ok: honest,
              contentPreserved: true,
              honestFallback: honest,
              detail,
              ...(owner ? { owner } : {}),
            });
            continue;
          }

          if (feature === 'asks') {
            let installCheckOk = true;
            let installDetail = '';
            let unobserved;
            if (setup === 'loop-applications') {
              const st = await runCli(binary, ['loop', 'status', '--json'], work, env);
              const check = evaluateLoopApplicationsStatus({
                status: st.status,
                stdout: st.stdout,
                platform: process.platform,
                appInRoot: process.platform === 'darwin' && existsSync('/Applications/Impeccable Loop.app'),
                requireSystemApp,
              });
              installCheckOk = check.ok;
              installDetail = check.detail;
              unobserved = check.unobserved;
            }
            const run = await runMcpCalls(binary, work, env, agent, [
              {
                name: 'loop.post',
                arguments: {
                  title: 'Pick header tone',
                  priority: 'normal',
                  target: { type: 'none' },
                  question_key: 'm:1',
                  request_id: 'm:1',
                  interaction: { kind: 'choose', options: [{ id: 'a', label: 'Dark' }] },
                },
              },
              {
                name: 'loop.withdraw',
                arguments: { id: '01a27600-0000-7000-8000-000000000003', reason: 'Matrix cleanup' },
              },
            ]);
            const [postRes, withdrawRes] = run.results;
            let honest = true;
            let detail = '';
            let owner;
            if (!installCheckOk) {
              honest = false;
              detail = installDetail;
              owner = 'loop';
            } else if (postRes?.timedOut || withdrawRes?.timedOut) {
              honest = false;
              detail = 'loop MCP call timed out';
              owner = 'loop';
            } else if (setup === 'no-account' || setup === 'mcp-signed-out') {
              honest = Boolean(postRes?.isError && !postRes.rpcError && /Sign in|impeccable login/i.test(postRes.text));
              detail = honest ? 'plain sign-in fallback line (agent asks in chat)' : `unexpected answer: ${postRes?.text.slice(0, 140)}`;
            } else if (setup === 'server-down') {
              honest = isHonestOfflineFallback(postRes);
              detail = honest ? 'plain server-down fallback line (agent asks in chat)' : `missing error line (or subprocess crash): ${postRes?.text}`;
            } else if (setup === 'pro-loop-running' || setup === 'version-skew') {
              const instructionsOk = !run.initInstructions.includes('loop.withdraw + why');
              honest = Boolean(postRes?.ok && /"connected":true/.test(postRes.text) && withdrawRes?.ok && instructionsOk);
              detail = honest ? 'loop.post connected=true + loop.withdraw(reason) succeeded' : `asks failed: post=${postRes?.text.slice(0, 80)} withdraw=${withdrawRes?.text.slice(0, 80)}`;
              if (!honest) owner = 'studio';
            } else {
              honest = Boolean(postRes?.ok && /"connected":false/.test(postRes.text) && withdrawRes?.ok);
              detail = honest ? `${installDetail}loop.post returned connected=false for honest chat fallback` : `expected connected=false, got: ${postRes?.text.slice(0, 140)}`;
              if (!honest) owner = 'loop';
            }
            results.push({
              feature,
              setup,
              agent,
              ok: honest,
              contentPreserved: true,
              honestFallback: honest,
              detail,
              ...(owner ? { owner } : {}),
              ...(unobserved ? { unobserved } : {}),
            });
            continue;
          }

          if (feature === 'taste') {
            const run = await runMcpCalls(binary, work, env, agent, [{ name: 'taste.get', arguments: { focus: 'web' } }]);
            const [tasteRes] = run.results;
            let honest = true;
            let detail = '';
            let owner;
            if (tasteRes?.timedOut) {
              honest = false;
              detail = 'taste.get timed out';
              owner = 'cli';
            } else if (setup === 'no-account' || setup === 'mcp-signed-out') {
              honest = Boolean(tasteRes?.isError && !tasteRes.rpcError && /Sign in|impeccable login/i.test(tasteRes.text));
              detail = honest ? 'plain sign-in fallback line' : `unexpected answer: ${tasteRes?.text.slice(0, 140)}`;
            } else if (setup === 'server-down') {
              honest = isHonestOfflineFallback(tasteRes);
              detail = honest ? 'plain offline fallback line' : `missing offline error line (or subprocess crash): ${tasteRes?.text}`;
            } else if (serverMode.tasteBetaWithoutScope) {
              honest = isHonestTasteBetaFallback(tasteRes);
              detail = honest
                ? 'honest taste fallback without re-auth loop under taste_beta'
                : /Sign in again:\s*run\s+`?npx impeccable login`?/i.test(tasteRes?.text ?? '')
                  ? 'infinite re-auth loop: taste.get returned 403 insufficient_scope -> "Sign in again: run npx impeccable login" while login omits taste:read under impeccable_taste_beta'
                  : `unhandled/empty taste.get response under taste_beta: ${tasteRes?.text?.slice(0, 140) || '(empty)'}`;
              if (!honest) owner = 'cli';
            } else {
              honest = Boolean(tasteRes?.ok && /"rules":\[/.test(tasteRes.text));
              detail = honest ? 'taste.get returned rules cleanly' : `taste.get failed: ${tasteRes?.text.slice(0, 140)}`;
              if (!honest) owner = 'account';
            }
            results.push({
              feature,
              setup,
              agent,
              ok: honest,
              contentPreserved: true,
              honestFallback: honest,
              detail,
              ...(owner ? { owner } : {}),
            });
          }
        } finally {
          cell.cleanup();
        }
      }
    }
  } finally {
    await fake.close();
  }
  return results;
}

export async function runMatrix(opts) {
  const features = opts.features?.length ? opts.features : FEATURES;
  const setups = opts.setups?.length ? opts.setups : SETUPS;
  const agents = opts.agents?.length ? opts.agents : AGENTS;
  const all = [];
  for (const setup of setups) {
    const chunk = await evaluateSetup(opts.binary, setup, features, agents, Boolean(opts.requireSystemApp));
    all.push(...chunk);
  }
  return summarizeMatrix(all);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const argv = process.argv.slice(2);
  const flag = (name) => {
    const i = argv.indexOf(name);
    return i >= 0 ? argv[i + 1] : undefined;
  };
  const jsonOut = argv.includes('--json');
  const reportOnly = argv.includes('--report-only');
  const requireSystemApp = argv.includes('--require-system-app');
  const fArg = flag('--feature');
  const sArg = flag('--setup');
  const aArg = flag('--agent');
  if (fArg && !FEATURES.includes(fArg)) { console.error(`Unknown --feature: ${fArg}`); process.exit(2); }
  if (sArg && !SETUPS.includes(sArg)) { console.error(`Unknown --setup: ${sArg}`); process.exit(2); }
  if (aArg && !AGENTS.includes(aArg)) { console.error(`Unknown --agent: ${aArg}`); process.exit(2); }

  const binary = findImpeccableBinary(flag('--impeccable'), flag('--expected-version'));
  const summary = await runMatrix({
    binary,
    requireSystemApp,
    ...(fArg ? { features: [fArg] } : {}),
    ...(sArg ? { setups: [sArg] } : {}),
    ...(aArg ? { agents: [aArg] } : {}),
  });
  process.stdout.write(jsonOut ? `${JSON.stringify(summary, null, 2)}\n` : formatMatrixReport(summary));
  if (!reportOnly && summary.failed > 0) process.exit(1);
}
