/**
 * scripts/release-pro.mjs against an in-memory GitHub: the pin step merges
 * only a ready bump PR that pins the commit, touches only engine:bump's files
 * and passed its checks; the Pro builds go staging, then production, each
 * waited on. Nothing here touches the network.
 */
import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync, createVerify } from 'node:crypto';
import { releasePro, pinEngine, proRelease, dispatchPro, verifyProReady, github, NeedsPerson, BUMP_FILES } from '../scripts/release-pro.mjs';
import { appTokenSource } from '../scripts/lib/app-token.mjs';

const SHA = 'a'.repeat(40);
const OLD = 'b'.repeat(40);
const enc = (s) => Buffer.from(s).toString('base64');
const manifest = (sha) => ({ content: enc(`impeccable = { git = "https://github.com/pbakaus/impeccable", rev = "${sha}" }\n`) });

/** A fake pristine. `opts` shape the bump PR, its checks and the Pro runs. */
function fakePristine({ runId = true, pushDuringQueue = false, mergeQueue = false, publishJob = 'success', mainPins = OLD, draft = false, files = ['rules/Cargo.toml', 'rules/Cargo.lock', 'src/engine/pkg/engine_bg.wasm'], checks = 'success', pro = { staging: 'success', production: 'success' } } = {}) {
  const state = { main: mainPins, pr: null, calls: [], runs: [], others: [], nextRun: 100 };
  const api = async (method, route, body) => {
    state.calls.push(`${method} ${route.split('?')[0]}`);
    const contents = route.match(/\/contents\/(.+)\?ref=(.+)$/);
    if (method === 'GET' && contents) {
      const ref = decodeURIComponent(contents[2]);
      if (ref === 'main') return manifest(state.main);
      if (state.pr && ref === state.pr.head.sha) return manifest(SHA);
      const e = new Error('404'); e.status = 404; throw e;
    }
    if (method === 'POST' && route.endsWith('/engine-bump.yml/dispatches')) {
      assert.equal(body.inputs.rev, SHA);
      state.bumpInputs = body.inputs;
      state.pr = { number: 42, node_id: 'PR_42', draft, head: { sha: 'c'.repeat(40) } };
      return null;
    }
    if (method === 'GET' && route.endsWith('/pulls/42')) return { ...state.pr, state: state.merged ? 'closed' : 'open', merged: !!state.merged };
    if (method === 'POST' && route === '/graphql') {
      assert.equal(body.variables.id, 'PR_42');
      assert.match(body.query, /expectedHeadOid: \$head/);
      state.enqueuedHead = body.variables.head;
      state.enqueued = true;
      if (pushDuringQueue) {
        // Someone pushed to engine-bump after the checks: the queue must not take it.
        state.pr = { ...state.pr, head: { sha: 'd'.repeat(40) } };
        return { data: {} };
      }
      state.merged = true;
      state.main = SHA;
      return { data: {} };
    }
    if (method === 'GET' && route.includes('/pulls?')) return state.pr ? [state.pr] : [];
    if (method === 'GET' && route.endsWith('/pulls/42/files?per_page=100')) return files.map((filename) => ({ filename }));
    if (method === 'GET' && route.includes('/check-runs')) return { check_runs: [{ name: 'test', status: 'completed', conclusion: checks }] };
    if (method === 'PUT' && route.endsWith('/pulls/42/merge')) {
      if (mergeQueue) {
        const e = new Error('GitHub PUT merge: 405 {"message":"Changes must be made through the merge queue"}');
        e.status = 405;
        throw e;
      }
      assert.equal(body.merge_method, 'merge');
      state.merged = true;
      state.main = SHA;
      return { merged: true };
    }
    if (method === 'GET' && route.includes('/cli-pro-release.yml/runs')) return { workflow_runs: state.runs.map((r) => ({ id: r.id })) };
    if (method === 'POST' && route.endsWith('/cli-pro-release.yml/dispatches')) {
      // Production refuses unless main pins the engine commit (pristine's own check).
      const conclusion = body.inputs.target === 'production' && state.main !== SHA ? 'failure' : pro[body.inputs.target];
      // Someone else's run on pristine main lands first, with a lower id.
      state.others.push({ id: state.nextRun++, target: 'other', conclusion: 'success' });
      const id = state.nextRun++;
      state.runs.push({ id, target: body.inputs.target, conclusion });
      // GitHub answers 204 with no body unless return_run_details is true.
      return runId && body.return_run_details === true ? { workflow_run_id: id, run_url: `api/run/${id}`, html_url: `run/${id}` } : null;
    }
    const jobs = route.match(/\/actions\/runs\/(\d+)\/jobs/);
    if (method === 'GET' && jobs) return { jobs: [{ name: 'resolve', conclusion: 'success' }, { name: 'publish', conclusion: publishJob }] };
    const run = route.match(/\/actions\/runs\/(\d+)$/);
    if (method === 'GET' && run) {
      const r = [...state.runs, ...state.others].find((x) => x.id === Number(run[1]));
      return { status: 'completed', conclusion: r.conclusion, html_url: `run/${r.id}/${r.target}` };
    }
    throw new Error(`unexpected ${method} ${route}`);
  };
  return { api, state };
}

let t = 0;
const quick = { log: () => {}, sleep: async () => { t += 60_000; }, now: () => t };

describe('release pro step', () => {
  it('merges a clean bump PR, then builds staging before production', async () => {
    const { api, state } = fakePristine();
    await releasePro(api, { engine: '4.14.0', sha: SHA, ...quick });
    assert.equal(state.merged, true);
    assert.deepEqual(state.runs.map((r) => r.target), ['staging', 'production']);
    const order = state.calls.filter((c) => /dispatches|merge/.test(c));
    assert.deepEqual(order, [
      'POST /repos/renaissance-geek-inc/pristine/actions/workflows/engine-bump.yml/dispatches',
      'PUT /repos/renaissance-geek-inc/pristine/pulls/42/merge',
      'POST /repos/renaissance-geek-inc/pristine/actions/workflows/cli-pro-release.yml/dispatches',
      'POST /repos/renaissance-geek-inc/pristine/actions/workflows/cli-pro-release.yml/dispatches',
    ]);
  });

  it('skips the bump when pristine main already pins the commit', async () => {
    const { api, state } = fakePristine({ mainPins: SHA });
    await releasePro(api, { engine: '4.14.0', sha: SHA, ...quick });
    assert.equal(state.calls.some((c) => c.includes('engine-bump')), false);
    assert.equal(state.runs.length, 2);
  });

  it('stops for a person on a draft, a file engine:bump never writes, or failed checks, and never merges', async () => {
    for (const [opts, why] of [
      [{ draft: true }, /draft: the rule registry moved/],
      [{ files: ['rules/Cargo.toml', '.github/workflows/deploy.yml'] }, /never writes: \.github\/workflows\/deploy\.yml/],
      [{ checks: 'failure' }, /checks failed: test \(failure\)/],
    ]) {
      const { api, state } = fakePristine(opts);
      await assert.rejects(pinEngine(api, SHA, quick), (e) => e instanceof NeedsPerson && why.test(e.message));
      assert.equal(state.merged, undefined);
      assert.equal(state.runs.length, 0);
    }
  });

  it('a failed staging build stops before production', async () => {
    const { api, state } = fakePristine({ mainPins: SHA, pro: { staging: 'failure', production: 'success' } });
    await assert.rejects(releasePro(api, { engine: '4.14.0', sha: SHA, ...quick }), /staging Pro release failed/);
    assert.deepEqual(state.runs.map((r) => r.target), ['staging']);
  });

  it('enqueues in the merge queue when a direct merge is refused, and passes the ticket to the bump', async () => {
    const { api, state } = fakePristine({ mergeQueue: true });
    await releasePro(api, { engine: '4.14.0', sha: SHA, ticket: 'REN-2897', ...quick });
    assert.equal(state.enqueued, true);
    assert.equal(state.bumpInputs.ticket, 'REN-2897');
    assert.deepEqual(state.runs.map((r) => r.target), ['staging', 'production']);
  });

  it('gates on the run its own dispatch started, not an earlier foreign one', async () => {
    const { api, state } = fakePristine({ mainPins: SHA, pro: { staging: 'failure', production: 'success' } });
    await assert.rejects(releasePro(api, { engine: '4.14.0', sha: SHA, ...quick }), /staging Pro release failed/);
    assert.ok(state.calls.every((c) => !c.endsWith(`/actions/runs/${state.others[0].id}`)), 'never reads the foreign run');
  });

  it('a dispatch that names no run stops for a person', async () => {
    const { api } = fakePristine({ mainPins: SHA, runId: false });
    await assert.rejects(proRelease(api, '4.14.0', 'staging', quick), (e) => e instanceof NeedsPerson && /no run id/.test(e.message));
  });

  it('the merge queue takes only the checked head, and a later push stops for a person', async () => {
    const { api, state } = fakePristine({ mergeQueue: true, pushDuringQueue: true });
    await assert.rejects(pinEngine(api, SHA, quick), (e) => e instanceof NeedsPerson && /changed after it was checked/.test(e.message));
    assert.equal(state.enqueuedHead, 'c'.repeat(40));
  });

  it('renews the app token before it expires, and signs the JWT with the app key', async () => {
    const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
    let clock = Date.parse('2026-12-02T00:00:00Z');
    const minted = [];
    const request = async (url, init) => {
      const jwt = init.headers.authorization.replace('Bearer ', '');
      const [h, p, sig] = jwt.split('.');
      assert.ok(createVerify('RSA-SHA256').update(`${h}.${p}`).verify(publicKey, Buffer.from(sig, 'base64url')));
      assert.equal(JSON.parse(Buffer.from(p, 'base64url')).iss, '123');
      if (url.endsWith('/repos/renaissance-geek-inc/pristine/installation')) return new Response(JSON.stringify({ id: 9 }));
      assert.ok(url.endsWith('/app/installations/9/access_tokens'));
      const body = JSON.parse(init.body);
      assert.deepEqual(body, { repositories: ['pristine'], permissions: { checks: 'read' } });
      minted.push(`tok${minted.length}`);
      return new Response(JSON.stringify({ token: minted.at(-1), expires_at: new Date(clock + 3_600_000).toISOString() }));
    };
    const token = appTokenSource({ appId: 123, privateKey: privateKey.export({ format: 'pem', type: 'pkcs8' }), repo: 'renaissance-geek-inc/pristine', permissions: { checks: 'read' }, request, now: () => clock });
    const seen = [];
    const api = github(token, { request: async (_url, init) => { seen.push(init.headers.authorization); return new Response('{}'); } });
    await api('GET', '/x');
    clock += 30 * 60_000;
    await api('GET', '/x');
    clock += 25 * 60_000;
    await api('GET', '/x');
    assert.deepEqual(seen, ['Bearer tok0', 'Bearer tok0', 'Bearer tok1']);
  });

  it('a successful run without a successful publish job does not count', async () => {
    const { api } = fakePristine({ mainPins: SHA, publishJob: 'skipped' });
    await assert.rejects(releasePro(api, { engine: '4.14.0', sha: SHA, ...quick }), /no successful publish job/);
  });

  it('the bump file pattern matches what engine:bump writes, and nothing else', () => {
    for (const f of ['rules/Cargo.toml', 'rules/pro-cli/Cargo.lock', 'src/engine/pkg/impeccable_bg.wasm', 'src/engine/BUILD-INFO.json', 'src/assets/antipatterns.json', 'src/agents/harnesses.json', 'src/agents/harnesses.rev', 'test/engine-workerd.spec.ts']) assert.ok(BUMP_FILES.test(f), f);
    for (const f of ['src/engine/pkg/sub/x.js', 'rules/src/lib.rs', 'package.json', 'src/assets/other.json', 'src/agents/other.json']) assert.ok(!BUMP_FILES.test(f), f);
  });

  it('pinEngine fails fast within one poll when engine-bump.yml fails instead of polling to timeout', async () => {
    let clock = 0;
    const sleeps = [];
    let polls = 0;
    const api = async (method, route, body) => {
      if (method === 'GET' && route.includes('/contents/')) return manifest(OLD);
      if (method === 'POST' && route.endsWith('/engine-bump.yml/dispatches')) {
        assert.equal(body.return_run_details, true);
        return { workflow_run_id: 777, html_url: 'https://github.com/example/runs/777' };
      }
      if (method === 'GET' && route.includes('/pulls?')) return [];
      if (method === 'GET' && route.endsWith('/actions/runs/777')) {
        polls++;
        return polls < 2
          ? { status: 'in_progress', conclusion: null, html_url: 'https://github.com/example/runs/777' }
          : { status: 'completed', conclusion: 'failure', html_url: 'https://github.com/example/runs/777' };
      }
      throw new Error(`unexpected ${method} ${route}`);
    };
    await assert.rejects(
      pinEngine(api, SHA, { log: () => {}, now: () => clock, sleep: async (ms) => { sleeps.push(ms); clock += ms; } }),
      (e) => e instanceof NeedsPerson && /engine-bump\.yml failed \(failure\): https:\/\/github\.com\/example\/runs\/777/.test(e.message),
    );
    assert.deepEqual(sleeps, [30_000]);
  });

  it('dispatchPro kicks off engine-bump or staging Pro build without waiting', async () => {
    const f1 = fakePristine({ mainPins: OLD });
    const r1 = await dispatchPro(f1.api, { engine: '0.1.50', sha: SHA, ticket: 'TICKET-1', log: () => {} });
    assert.equal(r1.action, 'dispatched-bump');
    assert.deepEqual(f1.state.bumpInputs, { rev: SHA, ticket: 'TICKET-1' });
    assert.equal(f1.state.merged, undefined);

    const f2 = fakePristine({ mainPins: SHA });
    const r2 = await dispatchPro(f2.api, { engine: '0.1.50', sha: SHA, log: () => {} });
    assert.equal(r2.action, 'dispatched-staging');
    assert.equal(f2.state.runs.length, 1);
    assert.equal(f2.state.runs[0].target, 'staging');
  });

  it('verifyProReady requires main pin and an exact production Pro build with successful publish job', async () => {
    const makeApi = ({ main = SHA, runs = [], publish = 'success' } = {}) => async (method, route) => {
      if (method === 'GET' && route.includes('/contents/')) return manifest(main);
      if (method === 'GET' && route.includes('/cli-pro-release.yml/runs')) return { workflow_runs: runs };
      if (method === 'GET' && route.includes('/jobs')) return { jobs: [{ name: 'publish', conclusion: publish }] };
      throw new Error(`unexpected ${method} ${route}`);
    };
    // Unpinned main refuses.
    await assert.rejects(verifyProReady(makeApi({ main: OLD }), { engine: '0.1.5', sha: SHA, log: () => {} }), NeedsPerson);
    // Staging-only or prefix-only (0.1.50 when looking for 0.1.5) refuses.
    await assert.rejects(
      verifyProReady(makeApi({
        runs: [
          { id: 1, conclusion: 'success', display_title: 'Pro CLI release (release staging 0.1.5)' },
          { id: 2, conclusion: 'success', display_title: 'Pro CLI release (release production 0.1.50)' },
        ],
      }), { engine: '0.1.5', sha: SHA, log: () => {} }),
      NeedsPerson,
    );
    // Failed publish job refuses.
    await assert.rejects(
      verifyProReady(makeApi({
        runs: [{ id: 3, conclusion: 'success', display_title: 'Pro CLI release (release production 0.1.5)' }],
        publish: 'skipped',
      }), { engine: '0.1.5', sha: SHA, log: () => {} }),
      NeedsPerson,
    );
    // Exact production run with successful publish job passes.
    const ok = await verifyProReady(makeApi({
      runs: [{ id: 4, conclusion: 'success', display_title: 'Pro CLI release (release production 0.1.5)', html_url: 'https://example/run/4' }],
      publish: 'success',
    }), { engine: '0.1.5', sha: SHA, log: () => {} });
    assert.equal(ok.id, 4);

    // Paginates past a full first page of staging runs to find a production run on page 2.
    const pagedApi = async (method, route) => {
      if (method === 'GET' && route.includes('/contents/')) return manifest(SHA);
      if (method === 'GET' && route.includes('&page=1')) {
        return { workflow_runs: Array.from({ length: 100 }, (_, i) => ({ id: 100 + i, conclusion: 'success', display_title: 'Pro CLI release (release staging 0.1.5)' })) };
      }
      if (method === 'GET' && route.includes('&page=2')) {
        return { workflow_runs: [{ id: 250, conclusion: 'success', display_title: 'Pro CLI release (release production 0.1.5)', html_url: 'https://example/run/250' }] };
      }
      if (method === 'GET' && route.includes('/jobs')) return { jobs: [{ name: 'publish', conclusion: 'success' }] };
      throw new Error(`unexpected ${method} ${route}`);
    };
    const paged = await verifyProReady(pagedApi, { engine: '0.1.5', sha: SHA, log: () => {} });
    assert.equal(paged.id, 250);
  });

  it('verifyProReady accepts auto staging->production push runs only when engine, publish, and head_sha pin match', async () => {
    const HEAD_OK = 'c65d2e1d06c3a8229ac3f320845fa22de7cc67fd';
    const HEAD_OLD = '1111111111111111111111111111111111111111';
    const makeApi = ({ runs = [], jobsByRun = {}, pinByRef = { main: SHA, [HEAD_OK]: SHA, [HEAD_OLD]: OLD } } = {}) => async (method, route) => {
      if (method === 'GET' && route.includes('/contents/')) {
        const ref = new URL(`https://example${route}`).searchParams.get('ref');
        return manifest(pinByRef[ref] ?? OLD);
      }
      if (method === 'GET' && route.includes('/cli-pro-release.yml/runs')) return { workflow_runs: runs };
      const jobMatch = route.match(/\/actions\/runs\/(\d+)\/jobs/);
      if (method === 'GET' && jobMatch) return { jobs: jobsByRun[Number(jobMatch[1])] ?? [] };
      throw new Error(`unexpected ${method} ${route}`);
    };

    // Auto run for a different engine (0.1.50 vs 0.1.5) refuses.
    await assert.rejects(
      verifyProReady(makeApi({
        runs: [{ id: 10, conclusion: 'success', head_sha: HEAD_OK, display_title: 'Pro CLI release (auto staging->production)' }],
        jobsByRun: { 10: [{ name: 'publish-staging (0.1.50)', conclusion: 'success' }, { name: 'publish', conclusion: 'success' }] },
      }), { engine: '0.1.5', sha: SHA, log: () => {} }),
      NeedsPerson,
    );

    // Auto run without successful publish job refuses.
    await assert.rejects(
      verifyProReady(makeApi({
        runs: [{ id: 11, conclusion: 'success', head_sha: HEAD_OK, display_title: 'Pro CLI release (auto staging->production)' }],
        jobsByRun: { 11: [{ name: 'publish-staging (0.1.5)', conclusion: 'success' }, { name: 'publish', conclusion: 'skipped' }] },
      }), { engine: '0.1.5', sha: SHA, log: () => {} }),
      NeedsPerson,
    );

    // Auto run with matching engine and successful publish but non-success publish-staging refuses.
    await assert.rejects(
      verifyProReady(makeApi({
        runs: [{ id: 15, conclusion: 'success', head_sha: HEAD_OK, display_title: 'Pro CLI release (auto staging->production)' }],
        jobsByRun: { 15: [{ name: 'publish-staging (0.1.5)', conclusion: 'skipped' }, { name: 'publish', conclusion: 'success' }] },
      }), { engine: '0.1.5', sha: SHA, log: () => {} }),
      NeedsPerson,
    );

    // Auto run with missing or mismatched head_sha pin refuses.
    await assert.rejects(
      verifyProReady(makeApi({
        runs: [
          { id: 12, conclusion: 'success', display_title: 'Pro CLI release (auto staging->production)' },
          { id: 13, conclusion: 'success', head_sha: HEAD_OLD, display_title: 'Pro CLI release (auto staging->production)' },
        ],
        jobsByRun: {
          12: [{ name: 'publish-staging (0.1.5)', conclusion: 'success' }, { name: 'publish', conclusion: 'success' }],
          13: [{ name: 'publish-staging (0.1.5)', conclusion: 'success' }, { name: 'publish', conclusion: 'success' }],
        },
      }), { engine: '0.1.5', sha: SHA, log: () => {} }),
      NeedsPerson,
    );

    // Auto run with matching publish-staging (<engine>), publish success, and head_sha pin passes.
    const ok = await verifyProReady(makeApi({
      runs: [{ id: 14, conclusion: 'success', head_sha: HEAD_OK, display_title: 'Pro CLI release (auto staging->production)', html_url: 'https://example/run/14' }],
      jobsByRun: { 14: [{ name: 'publish-staging (0.1.5)', conclusion: 'success' }, { name: 'publish', conclusion: 'success' }] },
    }), { engine: '0.1.5', sha: SHA, log: () => {} });
    assert.equal(ok.id, 14);
  });
});
