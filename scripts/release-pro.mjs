#!/usr/bin/env node
/**
 * The release workflow's `pro` step (REN-2842, REN-2844): the Pro build for a
 * new engine, in the order pristine's own checks require.
 *
 *   node scripts/release-pro.mjs --engine X.Y.Z --sha <engine-v commit>
 *
 * GH_TOKEN is the impeccable-release GitHub App's token for
 * renaissance-geek-inc/pristine (actions, contents, pull requests: write).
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

export const PRISTINE = 'renaissance-geek-inc/pristine';
export const BUMP_BRANCH = 'engine-bump';
// What engine:bump writes (pristine's engine-bump.yml, "Apply the patch").
export const BUMP_FILES = /^(rules\/(pro-cli\/)?Cargo\.(toml|lock)|src\/engine\/pkg\/[^/]+|src\/engine\/BUILD-INFO\.json|src\/assets\/(detect-bundle\.js\.txt|antipatterns\.json)|test\/engine-workerd\.spec\.ts)$/;
const PIN_FILES = ['rules/Cargo.toml', 'rules/pro-cli/Cargo.toml'];

export class NeedsPerson extends Error {}

/** A GitHub REST client over fetch; `request` is injectable for tests. */
export function github(token, { request = fetch, base = 'https://api.github.com' } = {}) {
  return async (method, route, body) => {
    const res = await request(`${base}${route}`, {
      method,
      headers: { authorization: `Bearer ${token}`, accept: 'application/vnd.github+json', 'x-github-api-version': '2022-11-28', 'user-agent': 'impeccable-release' },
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
    const res = await api('POST', '/graphql', { query: 'mutation($id: ID!) { enqueuePullRequest(input: { pullRequestId: $id }) { mergeQueueEntry { position } } }', variables: { id: pr.node_id } });
    if (res?.errors?.length) throw new NeedsPerson(`${repo}#${pr.number} couldn't join the merge queue: ${res.errors.map((x) => x.message).join('; ')}`);
    log(`→ ${repo}#${pr.number} is in the merge queue`);
  }
  await until(`${repo}#${pr.number} to merge`, async () => {
    const cur = await api('GET', `/repos/${repo}/pulls/${pr.number}`);
    if (cur.state === 'closed' && !cur.merged) throw new NeedsPerson(`${repo}#${pr.number} was closed without merging`);
    return cur.merged;
  }, { timeoutMs: 90 * 60_000 * minutes, everyMs: 60_000 * minutes, sleep, now });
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

/** Step 1: pristine main pins `sha`. */
export async function pinEngine(api, sha, { ticket, log = console.log, sleep, now, minutes = 1 } = {}) {
  if (await pins(api, 'main', sha)) {
    log(`✓ pristine main already pins ${sha}`);
    return;
  }
  // The ticket names Paul's release decision, which pristine's decision-trace
  // check requires of every PR (REN-2151); engine-bump.yml puts it in the body.
  await api('POST', `/repos/${PRISTINE}/actions/workflows/engine-bump.yml/dispatches`, { ref: 'main', inputs: { rev: sha, ...(ticket ? { ticket } : {}) } });
  log(`→ dispatched pristine engine-bump.yml rev=${sha}`);
  const opts = (m) => ({ timeoutMs: m * 60_000 * minutes, everyMs: 60_000 * minutes, sleep, now });
  const pr = await until('the engine bump PR', async () => {
    const open = await api('GET', `/repos/${PRISTINE}/pulls?state=open&head=${encodeURIComponent(`renaissance-geek-inc:${BUMP_BRANCH}`)}`);
    const candidate = open[0];
    return candidate && (await pins(api, candidate.head.sha, sha)) ? candidate : null;
  }, opts(45));
  const problem = await bumpProblem(api, pr, sha);
  if (problem) throw new NeedsPerson(problem);
  const state = await until(`pristine#${pr.number}'s checks`, async () => {
    const s = await checksState(api, pr.head.sha);
    return s === 'pending' ? null : s;
  }, opts(120));
  if (state !== 'success') throw new NeedsPerson(`pristine#${pr.number}: ${state}`);
  await mergeOrEnqueue(api, PRISTINE, pr, { log, sleep, now, minutes });
  await until(`pristine main to pin ${sha}`, () => pins(api, 'main', sha), opts(15));
  log(`✓ pristine main pins ${sha}`);
}

/** Step 2: one cli-pro-release run for `target`, dispatched and waited on. */
export async function proRelease(api, engine, target, { log = console.log, sleep, now = Date.now, minutes = 1 } = {}) {
  const runsRoute = `/repos/${PRISTINE}/actions/workflows/cli-pro-release.yml/runs?event=workflow_dispatch&branch=main&per_page=20`;
  // The run this dispatch starts is the one that did not exist before it.
  const before = new Set((await api('GET', runsRoute)).workflow_runs.map((r) => r.id));
  await api('POST', `/repos/${PRISTINE}/actions/workflows/cli-pro-release.yml/dispatches`, { ref: 'main', inputs: { mode: 'release', engine, target } });
  log(`→ dispatched pristine cli-pro-release.yml engine=${engine} target=${target}`);
  const opts = (m) => ({ timeoutMs: m * 60_000 * minutes, everyMs: 60_000 * minutes, sleep, now });
  const id = await until(`the ${target} Pro release run to start`, async () => {
    const fresh = (await api('GET', runsRoute)).workflow_runs.filter((r) => !before.has(r.id));
    return fresh.length ? Math.min(...fresh.map((r) => r.id)) : null;
  }, opts(10));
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

async function main(argv) {
  const value = (name) => {
    const i = argv.indexOf(name);
    return i === -1 ? undefined : argv[i + 1];
  };
  const engine = value('--engine');
  const sha = value('--sha');
  const ticket = value('--ticket');
  if (ticket !== undefined && !/^REN-\d+$/.test(ticket)) throw new Error('--ticket must be a REN id');
  if (!/^\d+\.\d+\.\d+$/.test(engine ?? '') || !/^[0-9a-f]{40}$/.test(sha ?? '')) throw new Error('usage: release-pro.mjs --engine X.Y.Z --sha <40-hex commit>');
  if (!process.env.GH_TOKEN) throw new Error('GH_TOKEN must be the impeccable-release app token for renaissance-geek-inc/pristine');
  await releasePro(github(process.env.GH_TOKEN), { engine, sha, ticket });
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(`${error instanceof NeedsPerson ? '::error title=Pro needs a person::' : '✗ '}${error.message}`);
    process.exit(error instanceof NeedsPerson ? 4 : 1);
  });
}
