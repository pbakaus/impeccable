/**
 * Tests for scripts/check-pro-rules.mjs: fail-closed production Pro rules gate
 * across 200/404/5xx/redirect/timeout/malformed/mismatch cases plus CLI exit & stderr.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import { checkProRules, resolveCliBase, resolveEngineVersion, DEFAULT_PRO_RULES_BASE } from '../scripts/check-pro-rules.mjs';
import { ENGINE_TARGETS } from '../scripts/fetch-engine.mjs';

const execFileAsync = promisify(execFile);

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SCRIPT = path.join(REPO_ROOT, 'scripts', 'check-pro-rules.mjs');
const EMPTY_ROOT = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-pro-rules-empty-'));
process.once('exit', () => fs.rmSync(EMPTY_ROOT, { recursive: true, force: true }));

function jsonRes(status, body) {
  return {
    status,
    ok: status >= 200 && status < 300,
    json: async () => body,
    body: { cancel: async () => {} },
  };
}

function startServer(handler) {
  return new Promise((resolve) => {
    const server = http.createServer(handler);
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address();
      resolve({ server, base: `http://127.0.0.1:${port}` });
    });
  });
}

describe('checkProRules', () => {
  it('passes when the endpoint returns 200 ready with all five targets', async () => {
    let seenUrl;
    let seenInit;
    const result = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      base: DEFAULT_PRO_RULES_BASE,
      fetchImpl: async (url, init) => {
        seenUrl = url;
        seenInit = init;
        return jsonRes(200, { engine: '0.1.54', ready: true, targets: [...ENGINE_TARGETS] });
      },
    });
    assert.equal(result.ok, true);
    assert.equal(seenUrl, 'https://api.impeccable.style/cli/v1/releases/0.1.54');
    assert.equal(seenInit.redirect, 'error');
    assert.deepEqual(result.targets, ENGINE_TARGETS);
  });

  it('fails closed with one plain line on JSON 404 (not published) and non-JSON 404 (endpoint unavailable)', async () => {
    const withMissing = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => jsonRes(404, { engine: '0.1.54', ready: false, missing: ['darwin-arm64', 'linux-x64'] }),
    });
    assert.equal(withMissing.ok, false);
    assert.equal(withMissing.message.includes('\n'), false);
    assert.match(withMissing.message, /production Pro rules for engine 0\.1\.54 are not published yet \(missing: darwin-arm64, linux-x64\)/);

    const plain404 = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => ({ status: 404, ok: false, json: async () => { throw new SyntaxError('not json'); } }),
    });
    assert.equal(plain404.ok, false);
    assert.equal(plain404.message.includes('\n'), false);
    assert.match(plain404.message, /production Pro rules check endpoint is unavailable for engine 0\.1\.54 \(HTTP 404\)\./);

    const mismatched404 = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => jsonRes(404, { error: 'not_found' }),
    });
    assert.equal(mismatched404.ok, false);
    assert.match(mismatched404.message, /endpoint is unavailable for engine 0\.1\.54 \(HTTP 404\)\./);
  });

  it('fails closed on 200 with incomplete targets, ready:false, wrong engine, or invalid JSON', async () => {
    const incomplete = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => jsonRes(200, { engine: '0.1.54', ready: true, targets: ENGINE_TARGETS.slice(0, 4) }),
    });
    assert.equal(incomplete.ok, false);
    assert.match(incomplete.message, /incomplete \(missing: windows-x64\)/);

    const notReady = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => jsonRes(200, { engine: '0.1.54', ready: false, targets: [...ENGINE_TARGETS] }),
    });
    assert.equal(notReady.ok, false);
    assert.match(notReady.message, /unexpected response/);

    const wrongEngine = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => jsonRes(200, { engine: '0.1.51', ready: true, targets: [...ENGINE_TARGETS] }),
    });
    assert.equal(wrongEngine.ok, false);
    assert.match(wrongEngine.message, /unexpected response/);

    const badJson = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => ({ status: 200, ok: true, json: async () => { throw new SyntaxError('bad'); } }),
    });
    assert.equal(badJson.ok, false);
    assert.match(badJson.message, /invalid JSON/);
  });

  it('fails closed on 5xx, network errors, and timeouts', async () => {
    const serverErr = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => jsonRes(503, { error: 'CLI_ARTIFACTS' }),
    });
    assert.equal(serverErr.ok, false);
    assert.match(serverErr.message, /answered HTTP 503/);

    const netErr = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      fetchImpl: async () => { throw new Error('ECONNREFUSED'); },
    });
    assert.equal(netErr.ok, false);
    assert.match(netErr.message, /could not verify production Pro rules for engine 0\.1\.54 \(ECONNREFUSED\)/);

    const timedOut = await checkProRules({
      version: '0.1.54',
      root: EMPTY_ROOT,
      timeoutMs: 15,
      fetchImpl: (_url, { signal }) => new Promise((_, reject) => {
        signal.addEventListener('abort', () => reject(signal.reason), { once: true });
      }),
    });
    assert.equal(timedOut.ok, false);
    assert.match(timedOut.message, /timed out after 15ms/);
  });

  it('refuses non-loopback IMPECCABLE_PRO_RULES_URL overrides', () => {
    assert.equal(resolveCliBase({}), DEFAULT_PRO_RULES_BASE);
    assert.equal(resolveCliBase({ IMPECCABLE_PRO_RULES_URL: 'http://127.0.0.1:4123' }), 'http://127.0.0.1:4123');
    assert.throws(() => resolveCliBase({ IMPECCABLE_PRO_RULES_URL: 'https://evil.example.com' }), /local loopback test server/);
    assert.throws(() => resolveCliBase({ IMPECCABLE_PRO_RULES_URL: 'https://api.impeccable.style' }), /local loopback test server/);
  });

  it('refuses when package.json optionalDependencies disagree with ENGINE_VERSION or an explicit engine', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-pro-rules-'));
    try {
      fs.writeFileSync(path.join(tmp, 'ENGINE_VERSION'), '0.1.54\n');
      fs.writeFileSync(path.join(tmp, 'package.json'), JSON.stringify({
        name: 'impeccable',
        version: '4.13.19',
        optionalDependencies: { '@impeccable/cli-darwin-arm64': '0.1.51' },
      }));
      assert.throws(() => resolveEngineVersion({ root: tmp }), /pins @impeccable\/cli-darwin-arm64@0\.1\.51 but expected engine 0\.1\.54/);
      assert.throws(() => resolveEngineVersion({ engine: '0.1.54', root: tmp }), /pins @impeccable\/cli-darwin-arm64@0\.1\.51 but expected engine 0\.1\.54/);
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });

  it('CLI exits 0 on 200 ready and exits 1 with exactly one stderr line on 404 or redirect', async () => {
    const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'impeccable-pro-rules-cli-'));
    fs.writeFileSync(path.join(tmpRoot, 'ENGINE_VERSION'), '0.1.54\n');
    fs.writeFileSync(path.join(tmpRoot, 'package.json'), JSON.stringify({
      name: 'impeccable',
      version: '4.13.19',
      optionalDependencies: Object.fromEntries(ENGINE_TARGETS.map((t) => [`@impeccable/cli-${t}`, '0.1.54'])),
    }));
    let mode = 'ready';
    const { server, base } = await startServer((req, res) => {
      if (mode === 'redirect') {
        res.writeHead(302, { Location: `${base}/other` });
        res.end();
        return;
      }
      if (mode === 'missing') {
        res.writeHead(404, { 'content-type': 'application/json' });
        res.end(JSON.stringify({ engine: '0.1.54', ready: false, missing: ['windows-x64'] }));
        return;
      }
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ engine: '0.1.54', ready: true, targets: [...ENGINE_TARGETS] }));
    });
    try {
      const { stdout: okOut } = await execFileAsync(process.execPath, [SCRIPT, '--engine', '0.1.54', '--root', tmpRoot], {
        encoding: 'utf8',
        env: { ...process.env, IMPECCABLE_PRO_RULES_URL: base },
      });
      assert.match(okOut, /Production Pro rules for engine 0\.1\.54 are published/);

      mode = 'missing';
      let caught;
      try {
        await execFileAsync(process.execPath, [SCRIPT, '--engine', '0.1.54', '--root', tmpRoot], {
          encoding: 'utf8',
          env: { ...process.env, IMPECCABLE_PRO_RULES_URL: base },
        });
      } catch (err) {
        caught = err;
      }
      assert.equal(caught?.code, 1);
      const errLines = String(caught.stderr).trim().split('\n');
      assert.equal(errLines.length, 1);
      assert.match(errLines[0], /^Refusing to publish impeccable: production Pro rules for engine 0\.1\.54 are not published yet \(missing: windows-x64\)\.$/);

      mode = 'redirect';
      let redirErr;
      try {
        await execFileAsync(process.execPath, [SCRIPT, '--engine', '0.1.54', '--root', tmpRoot], {
          encoding: 'utf8',
          env: { ...process.env, IMPECCABLE_PRO_RULES_URL: base },
        });
      } catch (err) {
        redirErr = err;
      }
      assert.equal(redirErr?.code, 1);
      assert.equal(String(redirErr.stderr).trim().split('\n').length, 1);
    } finally {
      await new Promise((r) => server.close(r));
      fs.rmSync(tmpRoot, { recursive: true, force: true });
    }
  });
});
