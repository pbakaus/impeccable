/**
 * scripts/release-finish.mjs against an in-memory GitHub: checksums go only
 * to a release branch, and the beta pointer PR merges only when its whole
 * diff is the pointer file and its checks passed, then waits for the live site.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { checksumsToReleaseBranch, moveBetaPointer, pointerJson, POINTER } from '../scripts/release-finish.mjs';
import { NeedsPerson } from '../scripts/release-pro.mjs';

const enc = (s) => Buffer.from(s).toString('base64');
const SUM = 'f'.repeat(64);
let t = 0;
const quick = { log: () => {}, sleep: async () => { t += 60_000; }, now: () => t };
const notFound = () => { const e = new Error('404'); e.status = 404; return e; };

function fakeGit({ files: start = {}, extraFile = null, checks = 'success' } = {}) {
  const repo = { files: { ...start }, branches: { main: {} }, prs: [], calls: [] };
  const api = async (method, route, body) => {
    repo.calls.push(`${method} ${route.split('?')[0]}`);
    const contents = route.match(/\/contents\/([^?]+)(?:\?ref=(.+))?$/);
    if (contents && method === 'GET') {
      const ref = decodeURIComponent(contents[2]);
      const text = (repo.branches[ref] ?? {})[contents[1]] ?? (ref === 'main' ? repo.files[contents[1]] : repo.branches[ref] && repo.files[contents[1]]);
      if (text === undefined) throw notFound();
      return { content: enc(text), sha: `sha-${contents[1]}` };
    }
    if (contents && method === 'PUT') {
      repo.branches[body.branch] ??= {};
      repo.branches[body.branch][contents[1]] = Buffer.from(body.content, 'base64').toString('utf8');
      return {};
    }
    if (route.endsWith('/git/ref/heads/main')) return { object: { sha: 'main-sha' } };
    if (method === 'POST' && route.endsWith('/git/refs')) {
      repo.branches[body.ref.replace('refs/heads/', '')] = {};
      return {};
    }
    if (method === 'GET' && route.includes('/pulls?')) return repo.prs.filter((p) => !p.merged);
    if (method === 'POST' && route.endsWith('/pulls')) {
      const pr = { number: 7, node_id: 'PR_7', head: { sha: 'head-sha', ref: body.head }, body: body.body };
      repo.prs.push(pr);
      return pr;
    }
    if (method === 'GET' && route.endsWith('/pulls/7/files?per_page=100')) {
      const changed = Object.keys(repo.branches[repo.prs[0].head.ref]).map((filename) => ({ filename }));
      return extraFile ? [...changed, { filename: extraFile }] : changed;
    }
    if (method === 'GET' && route.endsWith('/pulls/7')) return { ...repo.prs[0], state: repo.prs[0].merged ? 'closed' : 'open', merged: !!repo.prs[0].merged };
    if (method === 'GET' && route.includes('/check-runs')) return { check_runs: [{ name: 'build', status: 'completed', conclusion: checks }] };
    if (method === 'PUT' && route.endsWith('/pulls/7/merge')) {
      repo.prs[0].merged = true;
      Object.assign(repo.files, repo.branches[repo.prs[0].head.ref]);
      return {};
    }
    throw new Error(`unexpected ${method} ${route}`);
  };
  return { api, repo };
}

describe('release finish steps', () => {
  it('checksums go to the release branch only, and once', async () => {
    const { api, repo } = fakeGit({ files: { 'skill/scripts/engine-checksums.txt': 'old\n' } });
    repo.branches['release/4.14.0'] = {};
    const text = `# digests\n4.14.0 impeccable-linux-x64 ${SUM}\n`;
    assert.equal(await checksumsToReleaseBranch(api, { branch: 'release/4.14.0', text, log: () => {} }), true);
    assert.equal(repo.branches['release/4.14.0']['skill/scripts/engine-checksums.txt'], text);
    assert.equal(repo.files['skill/scripts/engine-checksums.txt'], 'old\n', 'main untouched');
    assert.equal(await checksumsToReleaseBranch(api, { branch: 'release/4.14.0', text, log: () => {} }), false);
    await assert.rejects(checksumsToReleaseBranch(api, { branch: 'main', text }), /only a release\/… branch, never main/);
  });

  it('beta pointer: opens a one-file PR naming the ticket, merges it after checks, waits for the live site', async () => {
    const { api, repo } = fakeGit({ files: { 'published-skill.json': '{"skills":"4.13.1","sha256":"x"}' } });
    let live = '4.13.1';
    const served = async () => {
      if (repo.prs[0]?.merged) live = '4.14.0';
      return live;
    };
    await moveBetaPointer(api, { version: '4.14.0', sha256: SUM, ticket: 'REN-2897', served, ...quick });
    assert.equal(repo.files[POINTER], pointerJson('4.14.0', SUM));
    assert.deepEqual(JSON.parse(repo.files[POINTER]), { skills: '4.14.0', sha256: SUM });
    assert.match(repo.prs[0].body, /^REN-2897: /);
  });

  it('beta pointer: stops for a person on an extra file, failed checks, or a beta older than stable', async () => {
    for (const [opts, why] of [
      [{ extraFile: 'site/pages/index.astro' }, /changes more than published-skill-beta\.json/],
      [{ checks: 'failure' }, /checks failed: build \(failure\)/],
    ]) {
      const { api, repo } = fakeGit({ files: { 'published-skill.json': '{"skills":"4.13.1","sha256":"x"}' }, ...opts });
      await assert.rejects(moveBetaPointer(api, { version: '4.14.0', sha256: SUM, served: async () => '4.14.0', ...quick }), (e) => e instanceof NeedsPerson && why.test(e.message));
      assert.equal(repo.prs[0].merged, undefined);
    }
    const { api } = fakeGit({ files: { 'published-skill.json': '{"skills":"4.15.0","sha256":"x"}' } });
    await assert.rejects(moveBetaPointer(api, { version: '4.14.0', sha256: SUM, ...quick }), /older than stable 4\.15\.0/);
  });

  it('beta pointer: already on main means no PR, only the live check', async () => {
    const { api, repo } = fakeGit({ files: { 'published-skill.json': '{"skills":"4.13.1","sha256":"x"}', [POINTER]: pointerJson('4.14.0', SUM) } });
    await moveBetaPointer(api, { version: '4.14.0', sha256: SUM, served: async () => '4.14.0', ...quick });
    assert.equal(repo.prs.length, 0);
  });
});
