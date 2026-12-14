import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { checkLoopRelease, recordLoopChecksum, parsePins } from '../../../scripts/check-loop-release.mjs';

test('platform pins coexist with unchanged macOS pins and refuse replacement', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'loop-platform-pins-'));
  const file = path.join(root, 'crates/cli/loop-checksums.txt');
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, '# pins\n');
  const original = globalThis.fetch;
  const urls = [];
  globalThis.fetch = async (url) => { urls.push(String(url)); return new Response('fixture'); };
  const options = { root, base: 'http://127.0.0.1:1234' };
  try {
    for (const platform of ['macos', 'linux-x86_64', 'linux-aarch64', 'windows-x86_64']) {
      await recordLoopChecksum('1.0.0', { ...options, platform });
    }
    assert.equal(await checkLoopRelease(options), 4);
    assert.deepEqual(urls.slice(0, 4).map(url => url.split('/').at(-1)), [
      'impeccable-loop-1.0.0.zip', 'impeccable-loop-1.0.0-linux-x86_64.tar.gz',
      'impeccable-loop-1.0.0-linux-aarch64.tar.gz', 'impeccable-loop-1.0.0-windows-x86_64.zip',
    ]);
    const before = fs.readFileSync(file, 'utf8');
    globalThis.fetch = async () => new Response('changed');
    await assert.rejects(recordLoopChecksum('1.0.0', { ...options, platform: 'windows-x86_64' }), /refusing to overwrite/);
    assert.equal(fs.readFileSync(file, 'utf8'), before);
    assert.throws(() => parsePins(`${'0'.repeat(64)} impeccable-loop-1.0.0-linux-arm.tar.gz`), /Invalid/);
  } finally {
    globalThis.fetch = original;
    fs.rmSync(root, { recursive: true, force: true });
  }
});
