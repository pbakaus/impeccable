#!/usr/bin/env node
/**
 * The release workflow's `pro` step (REN-2842, REN-2844): the Pro build for a
 * new engine, in the order pristine's own checks require.
 *
 *   node scripts/release-pro.mjs --engine X.Y.Z --sha <engine-v commit>
 *
 * RELEASE_APP_ID and RELEASE_APP_PRIVATE_KEY: the impeccable-release GitHub
 * App, from which the script mints its own installation tokens for
 * renaissance-geek-inc/pristine (actions, contents, pull requests: write;
 * checks: read) and renews them, since the waits below outlast the one hour a
 * token lives (scripts/lib/app-token.mjs). A fixed GH_TOKEN works for runs
 * shorter than that.
 *
 * 1. Pin: unless pristine main already pins the commit, dispatch pristine's
 *    engine-bump.yml with rev=<commit>; it opens (or updates) the bump PR on
 *    branch engine-bump. Merge that PR only when it is ready (a registry
 *    change opens it as a draft for a person to read), pins this commit, and
 *    touches only the files engine:bump writes, once every check passed;
 *    otherwise stop for a person. Then wait until main pins the commit.
 * 2. Build: dispatch pristine's cli-pro-release.yml for staging, wait for it
 *    to succeed, then production. Production refuses unless main pins
 *    engine-v<engine>, so the order holds on both sides.
 *
 * The Pro manifest itself (api.impeccable.style/cli/v1/manifest) answers only
 * a signed-in Pro account, so the gate is each run's success and its publish
 * job's success, which uploads all five targets (pristine-accounts, REN-2844).
 * pristine merges through a merge queue, so the bump PR is enqueued.
 */

import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { releaseToken } from './lib/app-token.mjs';

export const PRISTINE = 'renaissance-geek-inc/pristine';
export const BUMP_BRANCH = 'engine-bump';
// What engine:bump writes (pristine's engine-bump.yml, "Apply the patch").
export const BUMP_FILES = /^(rules\/(pro-cli\/)?Cargo\.(toml|lock)|src\/engine\/pkg\/[^/]+|src\/engine\/BUILD-INFO\.json|src\/assets\/(detect-bundle\.js\.txt|antipatterns\.json)|src\/agents\/harnesses\.(json|rev)|test\/engine-workerd\.spec\.ts)$/;
const PIN_FILES = ['rules/Cargo.toml', 'rules/pro-cli/Cargo.toml'];

export class NeedsPerson extends Error {}

export const PRISTINE_PERMISSIONS = { actions: 'write', contents: 'write', pull_requests: 'write', checks: 'read' };

/**
 * A GitHub REST client over fetch. `token` is a string or a function that
 * returns one (a renewing app token); `request` is injectable for tests.
 */
export function github(token, { request = fetch, base = 'https://api.github.com' } = {}) {
  return async (method, route, body) => {
    const bearer = typeof token === 'function' ? await token() : token;
    const res = await request(`${base}${route}`, {
      method,
      headers: { authorization: `Bearer ${bearer}`, accept: 'application/vnd.github+json', 'x-github-api-version': '2022-11-28', 'user-agent': 'impeccable-release' },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (res.status === 204) return null;
    const text = await res.text();
    if (!res.ok) {
      const err = new Error(`GitHub ${method} ${route}: ${res.status} ${text.slice(0, 200)}`);
      err.status = res.status;
      throw err;
    }
    return text ? JSON.parse(text) : null;
  };
}

const decode = (content) => Buffer.from(content, 'base64').toString('utf8');

/** Whether every Pro manifest at `ref` pins `sha` (engine:bump moves both). */
export async function pins(api, ref, sha) {
  for (const file of PIN_FILES) {
    let doc;
    try {
      doc = await api('GET', `/repos/${PRISTINE}/contents/${file}?ref=${encodeURIComponent(ref)}`);
    } catch (e) {
      if (e.status === 404) return false;
      throw e;
    }
    if (!decode(doc.content).includes(`rev = "${sha}"`)) return false;
  }
  return true;
}

/** Why the bump PR can't be merged by the run, or null when it can. */
export async function bumpProblem(api, pr, sha) {
  if (pr.draft) return `pristine#${pr.number} is a draft: the rule registry moved, so a person reads it and marks it ready`;
  const files = await api('GET', `/repos/${PRISTINE}/pulls/${pr.number}/files?per_page=100`);
  const outside = files.filter((f) => !BUMP_FILES.test(f.filename) || (f.previous_filename && !BUMP_FILES.test(f.previous_filename)));
  if (outside.length || files.length >= 100) return `pristine#${pr.number} touches files engine:bump never writes: ${outside.map((f) => f.filename).join(', ') || '(100+ files)'}`;
  if (!(await pins(api, pr.head.sha, sha))) return `pristine#${pr.number} does not pin ${sha}`;
  return null;
}

/** 'pending' | 'success' | a failure description, from the head's check runs. */
export async function checksState(api, headSha) {
  const { check_runs: runs } = await api('GET', `/repos/${PRISTINE}/commits/${headSha}/check-runs?per_page=100`);
  if (!runs.length || runs.some((r) => r.status !== 'completed')) return 'pending';
  const bad = runs.filter((r) => !['success', 'skipped', 'neutral'].includes(r.conclusion));
  return bad.length ? `checks failed: ${bad.map((r) => `${r.name} (${r.conclusion})`).join(', ')}` : 'success';
}

const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Merges `pr` in `repo`, through its merge queue when it has one (pristine
 * merges only that way), and waits until GitHub reports it merged. A merge
 * the repository's rules refuse stops for a person.
 */
export async function mergeOrEnqueue(api, repo, pr, { log = console.log, sleep, now, minutes = 1 } = {}) {
  try {
    await api('PUT', `/repos/${repo}/pulls/${pr.number}/merge`, { merge_method: 'merge', sha: pr.head.sha });
  } catch (e) {
    if (e.status !== 405 && e.status !== 422) throw e;
    if (!/merge queue/i.test(e.message)) throw new NeedsPerson(`${repo}#${pr.number} can't be merged by the release app: ${e.message}`);
    // expectedHeadOid: the queue takes exactly the head that was checked; a
    // push to the branch since then makes GitHub refuse the entry.
    const res = await api('POST', '/graphql', { query: 'mutation($id: ID!, $head: GitObjectID!) { enqueuePullRequest(input: { pullRequestId: $id, expectedHeadOid: $head }) { mergeQueueEntry { position } } }', variables: { id: pr.node_id, head: pr.head.sha } });
    if (res?.errors?.length) throw new NeedsPerson(`${repo}#${pr.number} couldn't join the merge queue: ${res.errors.map((x) => x.message).join('; ')}`);
    log(`→ ${repo}#${pr.number} is in the merge queue`);
  }
  await until(`${repo}#${pr.number} to merge`, async () => {
    const cur = await api('GET', `/repos/${repo}/pulls/${pr.number}`);
    if (cur.head?.sha && cur.head.sha !== pr.head.sha) throw new NeedsPerson(`${repo}#${pr.number} changed after it was checked (head ${cur.head.sha}, checked ${pr.head.sha})`);
    if (cur.state === 'closed' && !cur.merged) throw new NeedsPerson(`${repo}#${pr.number} was closed without merging`);
    return cur.merged;
  }, { timeoutMs: 90 * 60_000 * minutes, everyMs: 15_000 * minutes, sleep, now });
  log(`✓ merged ${repo}#${pr.number}`);
}

/** Polls `probe` until it returns a value, or throws after `timeoutMs`. */
export async function until(what, probe, { timeoutMs, everyMs, sleep = wait, now = Date.now }) {
  const end = now() + timeoutMs;
  for (;;) {
    const value = await probe();
    if (value !== undefined && value !== null && value !== false) return value;
    if (now() >= end) throw new Error(`timed out waiting for ${what}`);
    await sleep(everyMs);
  }
}

/** Step 1: pin `sha` on the Pro repo's main branch, failing fast if the bump run fails. */
export async function pinEngine(api, sha, { ticket, log = console.log, sleep, now, minutes = 1 } = {}) {
  if (await pins(api, 'main', sha)) {
    log(`✓ Pro repo main already pins ${sha}`);
    return;
  }
  const started = await api('POST', `/repos/${PRISTINE}/actions/workflows/engine-bump.yml/dispatches`, {
    ref: 'main',
    inputs: { rev: sha, ...(ticket ? { ticket } : {}) },
    return_run_details: true,
  });
  const bumpRunId = started?.workflow_run_id;
  log(`→ dispatched engine-bump.yml rev=${sha}${started?.html_url ? `: ${started.html_url}` : ''}`);
  const opts = (m, everySec = 60) => ({ timeoutMs: m * 60_000 * minutes, everyMs: everySec * 1_000 * minutes, sleep, now });
  const findOpenPr = async () => {
    const open = await api('GET', `/repos/${PRISTINE}/pulls?state=open&head=${encodeURIComponent(`renaissance-geek-inc:${BUMP_BRANCH}`)}`);
    const candidate = open[0];
    return candidate && (await pins(api, candidate.head.sha, sha)) ? candidate : null;
  };
  const pr = await until('the engine bump PR', async () => {
    const candidate = await findOpenPr();
    if (candidate) return candidate;
    if (Number.isInteger(bumpRunId)) {
      const run = await api('GET', `/repos/${PRISTINE}/actions/runs/${bumpRunId}`);
      if (run?.status === 'completed') {
        // Re-check once after completion in case the PR opened right before status flipped.
        const late = await findOpenPr();
        if (late) return late;
        if (await pins(api, 'main', sha)) return { alreadyOnMain: true };
        const url = run.html_url ?? String(bumpRunId);
        if (run.conclusion !== 'success') {
          throw new NeedsPerson(`engine-bump.yml failed (${run.conclusion}): ${url}`);
        }
        throw new NeedsPerson(`engine-bump.yml finished without opening a PR pinning ${sha}: ${url}`);
      }
    }
    return null;
  }, opts(45, 30));
  if (pr.alreadyOnMain) {
    log(`✓ Pro repo main already pins ${sha}`);
    return;
  }
  const problem = await bumpProblem(api, pr, sha);
  if (problem) throw new NeedsPerson(problem);
  const state = await until(`#${pr.number}'s checks`, async () => {
    const s = await checksState(api, pr.head.sha);
    return s === 'pending' ? null : s;
  }, opts(120));
  if (state !== 'success') throw new NeedsPerson(`#${pr.number}: ${state}`);
  await mergeOrEnqueue(api, PRISTINE, pr, { log, sleep, now, minutes });
  await until(`main to pin ${sha}`, () => pins(api, 'main', sha), opts(15));
  log(`✓ main pins ${sha}`);
}

/** Step 2: one cli-pro-release run for `target`, dispatched and waited on. */
export async function proRelease(api, engine, target, { log = console.log, sleep, now = Date.now, minutes = 1 } = {}) {
  // With return_run_details the dispatch answers 200 with the id of the run it
  // started (without it, an empty 204), so the gate below reads this run and
  // no other: a run someone else dispatched meanwhile can name another engine
  // or target. No id means it can't tell, so a person checks.
  const started = await api('POST', `/repos/${PRISTINE}/actions/workflows/cli-pro-release.yml/dispatches`, { ref: 'main', inputs: { mode: 'release', engine, target }, return_run_details: true });
  const id = started?.workflow_run_id;
  if (!Number.isInteger(id)) throw new NeedsPerson(`pristine's cli-pro-release.yml dispatch for ${target} returned no run id, so the release can't tell which run is its own: check the run on pristine, then rerun this job`);
  log(`→ dispatched pristine cli-pro-release.yml engine=${engine} target=${target}: ${started.html_url ?? id}`);
  const opts = (m) => ({ timeoutMs: m * 60_000 * minutes, everyMs: 60_000 * minutes, sleep, now });
  const run = await until(`the ${target} Pro release run to finish`, async () => {
    const r = await api('GET', `/repos/${PRISTINE}/actions/runs/${id}`);
    return r.status === 'completed' ? r : null;
  }, opts(150));
  if (run.conclusion !== 'success') throw new Error(`pristine's ${target} Pro release failed: ${run.html_url}`);
  // Its publish job uploads all five targets, so its success is every target
  // existing (what pristine's launch-check cli-pro-build verifies).
  const { jobs } = await api('GET', `/repos/${PRISTINE}/actions/runs/${id}/jobs?per_page=100`);
  const publish = jobs.find((j) => j.name === 'publish');
  if (!publish || publish.conclusion !== 'success') throw new Error(`pristine's ${target} Pro release has no successful publish job: ${run.html_url}`);
  log(`✓ Pro build for ${engine} published to ${target}: ${run.html_url}`);
  return run;
}

export async function releasePro(api, { engine, sha, ticket, log, sleep, now, minutes } = {}) {
  await pinEngine(api, sha, { ticket, log, sleep, now, minutes });
  // Concurrency keeps one release per bucket at a time, so staging then production, in order.
  for (const target of ['staging', 'production']) await proRelease(api, engine, target, { log, sleep, now, minutes });
}

/**
 * Non-blocking dispatch for decoupled beta releases: kicks off engine-bump.yml
 * (or cli-pro-release.yml staging when main already pins `sha`) and returns
 * immediately so beta releases finish in minutes instead of waiting on the Pro
 * repo's merge queue. Stable promotion enforces verifyProReady before moving.
 */
export async function dispatchPro(api, { engine, sha, ticket, log = console.log } = {}) {
  if (await pins(api, 'main', sha)) {
    const started = await api('POST', `/repos/${PRISTINE}/actions/workflows/cli-pro-release.yml/dispatches`, {
      ref: 'main',
      inputs: { mode: 'release', engine, target: 'staging' },
      return_run_details: true,
    });
    const url = started?.html_url ?? (started?.workflow_run_id ? String(started.workflow_run_id) : 'dispatched');
    log(`→ main already pins ${sha}; dispatched cli-pro-release.yml (staging) for ${engine}: ${url}`);
    return { action: 'dispatched-staging', runId: started?.workflow_run_id ?? null, url };
  }
  const started = await api('POST', `/repos/${PRISTINE}/actions/workflows/engine-bump.yml/dispatches`, {
    ref: 'main',
    inputs: { rev: sha, ...(ticket ? { ticket } : {}) },
    return_run_details: true,
  });
  const url = started?.html_url ?? (started?.workflow_run_id ? String(started.workflow_run_id) : 'dispatched');
  log(`→ dispatched engine-bump.yml rev=${sha}: ${url}`);
  return { action: 'dispatched-bump', runId: started?.workflow_run_id ?? null, url };
}

export const PRISTINE_DISPATCH_PERMISSIONS = { actions: 'write', contents: 'read' };
export const PRISTINE_READ_PERMISSIONS = { actions: 'read', contents: 'read' };

/**
 * Gate for stable promotion: verifies main pins `sha` and a production Pro
 * release run for `engine` finished with a successful publish job.
 */
export async function verifyProReady(api, { engine, sha, log = console.log } = {}) {
  if (!(await pins(api, 'main', sha))) {
    throw new NeedsPerson(`Pro repo main does not pin engine ${engine} (${sha}) yet: merge the engine bump PR and publish the production Pro build before promoting to stable`);
  }
  const escaped = engine.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const manual = new RegExp(`\\(release production ${escaped}\\)$`);
  const auto = /\(auto staging->production\)$/;
  const stagingJob = `publish-staging (${engine})`;
  const maxPages = 20;
  let exhausted = false;
  for (let page = 1; page <= maxPages; page++) {
    const { workflow_runs: runs = [] } = await api('GET', `/repos/${PRISTINE}/actions/workflows/cli-pro-release.yml/runs?branch=main&status=success&per_page=100&page=${page}`);
    for (const run of runs) {
      if (run.conclusion !== 'success') continue;
      const title = String(run.display_title ?? '');
      const isManual = manual.test(title);
      const isAuto = !isManual && auto.test(title);
      if (!isManual && !isAuto) continue;
      const { jobs = [] } = await api('GET', `/repos/${PRISTINE}/actions/runs/${run.id}/jobs?per_page=100`);
      const publish = jobs.find((j) => j.name === 'publish');
      if (publish?.conclusion !== 'success') continue;
      if (isAuto) {
        const staged = jobs.find((j) => j.name === stagingJob);
        if (staged?.conclusion !== 'success') continue;
        if (!run.head_sha || !(await pins(api, run.head_sha, sha))) continue;
      }
      log(`✓ production Pro build for ${engine} is live: ${run.html_url ?? run.id}`);
      return run;
    }
    if (runs.length < 100) {
      exhausted = true;
      break;
    }
  }
  const detail = exhausted ? '' : ` (searched ${maxPages * 100} successful runs without exhausting history)`;
  throw new NeedsPerson(`no successful production Pro build found for engine ${engine}${detail}: finish cli-pro-release.yml (target=production, engine=${engine}) before promoting to stable`);
}

async function main(argv) {
  const value = (name) => {
    const i = argv.indexOf(name);
    return i === -1 ? undefined : argv[i + 1];
  };
  const engine = value('--engine');
  const sha = value('--sha');
  const ticket = value('--ticket');
  const dispatchOnly = argv.includes('--dispatch-only');
  if (ticket !== undefined && !/^REN-\d+$/.test(ticket)) throw new Error('--ticket must be a REN id');
  if (!/^\d+\.\d+\.\d+$/.test(engine ?? '') || !/^[0-9a-f]{40}$/.test(sha ?? '')) throw new Error('usage: release-pro.mjs --engine X.Y.Z --sha <40-hex commit> [--dispatch-only]');
  if (dispatchOnly) {
    await dispatchPro(github(releaseToken(PRISTINE, PRISTINE_DISPATCH_PERMISSIONS)), { engine, sha, ticket });
  } else {
    await releasePro(github(releaseToken(PRISTINE, PRISTINE_PERMISSIONS)), { engine, sha, ticket });
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`${error instanceof NeedsPerson ? '::error title=Pro needs a person::' : '✗ '}${error.message}`);
    process.exit(error instanceof NeedsPerson ? 4 : 1);
  });
}
