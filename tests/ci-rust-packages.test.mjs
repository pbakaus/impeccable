import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { packageArgs, changedPaths } from '../scripts/ci-rust-packages.mjs';

const packages = [
  { name: 'impeccable-account', dir: 'crates/account', deps: [] },
  { name: 'impeccable-mcp', dir: 'crates/mcp', deps: ['impeccable-account'] },
  { name: 'impeccable', dir: 'crates/cli', deps: ['impeccable-mcp'] },
  { name: 'impeccable-core', dir: 'crates/core', deps: [] },
];
const select = (changed, options = {}) => packageArgs({
  eventName: 'pull_request', changed, packages, searchCrates: () => [], ...options,
});

test('selects exactly the changed crate and transitive reverse dependencies', () => {
  assert.deepEqual(select(['crates/account/src/lib.rs']),
    ['-p', 'impeccable', '-p', 'impeccable-account', '-p', 'impeccable-mcp']);
  assert.deepEqual(select(['crates/mcp/src/lib.rs']), ['-p', 'impeccable', '-p', 'impeccable-mcp']);
  assert.deepEqual(select(['crates/cli/src/main.rs']), ['-p', 'impeccable']);
});

test('unions crates without duplicate arguments and sorts deterministically', () => {
  assert.deepEqual(select(['crates/mcp/src/lib.rs', 'crates/cli/src/main.rs', 'crates/core/src/lib.rs']),
    ['-p', 'impeccable', '-p', 'impeccable-core', '-p', 'impeccable-mcp']);
});

for (const file of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml', '.cargo/config.toml', '.config/nextest.toml', '.github/workflows/ci.yml']) {
  test(`${file} forces the workspace`, () => assert.deepEqual(select([file]), ['--workspace']));
}
for (const eventName of ['push', 'schedule', 'workflow_dispatch', '', 'unknown']) {
  test(`${eventName || 'local'} runs the workspace`, () => {
    assert.deepEqual(select(['crates/cli/src/main.rs'], { eventName }), ['--workspace']);
  });
}

test('missing diff and no affected crate fall back to workspace', () => {
  for (const changed of [null, [], ['README.md'], ['crates/deleted/src/lib.rs']]) {
    assert.deepEqual(select(changed), ['--workspace']);
  }
});

test('external fixture readers participate in reverse dependency closure', () => {
  assert.deepEqual(select(['tests/fixtures/example.html'], {
    searchCrates: (terms) => {
      assert.ok(terms.includes('"tests/fixtures/example.html'));
      return ['crates/account/tests/fixture.rs'];
    },
  }), ['-p', 'impeccable', '-p', 'impeccable-account', '-p', 'impeccable-mcp']);
});

test('known oracle vector readers are selected without a literal source match', () => {
  assert.deepEqual(select(['tests/oracle/vectors/example.json']), ['-p', 'impeccable-core', '-p', 'impeccable-html']);
});

test('diff preserves unusual names and both sides of renames', () => {
  const result = changedPaths({ eventName: 'pull_request', baseRef: 'main', sha: 'abc123', git: (args) => {
    assert.deepEqual(args, ['diff', '--name-only', '--no-renames', '-z', 'origin/main...abc123']);
    return 'crates/cli/old.rs\0tests/fixtures/café file.html\0';
  } });
  assert.deepEqual(result, ['crates/cli/old.rs', 'tests/fixtures/café file.html']);
});

test('failed or unavailable base diff safely returns null', () => {
  const git = () => { throw new Error('no merge base'); };
  assert.equal(changedPaths({ eventName: 'pull_request', baseRef: 'missing', git }), null);
  assert.equal(changedPaths({ eventName: 'pull_request', git }), null);
  assert.equal(changedPaths({ eventName: 'push', baseRef: 'main', git }), null);
});

test('CLI emits a single safe GitHub output without requiring cargo on non-PR events', () => {
  const dir = mkdtempSync(join(tmpdir(), 'ci-rust-packages-'));
  try {
    const output = join(dir, 'output');
    const result = spawnSync(process.execPath, ['scripts/ci-rust-packages.mjs'], {
      encoding: 'utf8', env: { ...process.env, GITHUB_EVENT_NAME: 'schedule', GITHUB_OUTPUT: output },
    });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(result.stdout, '--workspace\n');
    assert.equal(readFileSync(output, 'utf8'), 'rust_packages=--workspace\n');
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
