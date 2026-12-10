#!/usr/bin/env node
/**
 * Release-environment protection guard (REN-3447).
 *
 * GitHub creates an environment on first use with no protection rules, and a
 * repository-level `RELEASE_ENVIRONMENT_PROTECTED` variable can pass even when
 * the `release` environment has zero required reviewers (observed on
 * promote.yml run 48544692644). This guard reads the environment's real
 * protection rules from GitHub's REST API and refuses unless at least one
 * required reviewer is configured.
 *
 *   node scripts/check-release-environment.mjs [--repo pbakaus/impeccable] [--environment release]
 */

import path from 'node:path';
import { fileURLToPath } from 'node:url';

const REPO_RE = /^[A-Za-z0-9._-]+\/[A-Za-z0-9._-]+$/;

/**
 * Validate a GitHub environment payload from
 * `GET /repos/{owner}/{repo}/environments/{environment_name}`.
 * Pure: takes the decoded JSON object and returns { ok, reviewers, reason }.
 */
export function verifyReleaseEnvironment(envDoc, { repo = 'pbakaus/impeccable', environment = 'release' } = {}) {
  if (!envDoc || typeof envDoc !== 'object' || !Array.isArray(envDoc.protection_rules)) {
    return {
      ok: false,
      reviewers: [],
      reason: `environment '${environment}' on ${repo} returned an invalid protection_rules payload`,
    };
  }
  const rule = envDoc.protection_rules.find((r) => r && r.type === 'required_reviewers');
  const raw = Array.isArray(rule?.reviewers) ? rule.reviewers : [];
  const reviewers = raw
    .map((entry) => entry?.reviewer?.login || entry?.reviewer?.slug || entry?.reviewer?.name || null)
    .filter(Boolean);
  if (!rule || reviewers.length === 0) {
    return {
      ok: false,
      reviewers: [],
      reason: `environment '${environment}' on ${repo} has no required_reviewers protection rule configured (add at least one required reviewer in Settings -> Environments -> ${environment})`,
    };
  }
  return { ok: true, reviewers };
}

/**
 * Fetch the environment from GitHub's REST API and verify its protection rules.
 * Sends Authorization strictly to api.github.com when a token is provided.
 */
export async function checkReleaseEnvironment({
  repo = process.env.GITHUB_REPOSITORY || 'pbakaus/impeccable',
  environment = 'release',
  token = process.env.GITHUB_TOKEN || process.env.GH_TOKEN || '',
  fetchImpl = fetch,
} = {}) {
  if (!REPO_RE.test(repo)) {
    return { ok: false, reviewers: [], reason: `invalid repository name: ${repo}` };
  }
  if (!environment || /[\r\n/]/.test(environment)) {
    return { ok: false, reviewers: [], reason: `invalid environment name: ${environment}` };
  }
  const url = `https://api.github.com/repos/${repo}/environments/${encodeURIComponent(environment)}`;
  const headers = {
    accept: 'application/vnd.github+json',
    'cache-control': 'no-cache',
    'user-agent': 'impeccable-release',
  };
  if (token) headers.authorization = `Bearer ${token}`;

  let res;
  try {
    res = await fetchImpl(url, { headers });
  } catch (err) {
    return {
      ok: false,
      reviewers: [],
      reason: `failed to query GitHub API for environment '${environment}' on ${repo}: ${err.message}`,
    };
  }
  if (res.status === 404) {
    return {
      ok: false,
      reviewers: [],
      reason: `environment '${environment}' does not exist on ${repo} (create it with required reviewers in Settings -> Environments)`,
    };
  }
  if (!res.ok) {
    return {
      ok: false,
      reviewers: [],
      reason: `GitHub API returned HTTP ${res.status} reading environment '${environment}' on ${repo}`,
    };
  }
  let body;
  try {
    body = await res.json();
  } catch (err) {
    return {
      ok: false,
      reviewers: [],
      reason: `GitHub API returned invalid JSON for environment '${environment}' on ${repo}: ${err.message}`,
    };
  }
  return verifyReleaseEnvironment(body, { repo, environment });
}

async function main(argv = process.argv.slice(2)) {
  const value = (flag) => {
    const i = argv.indexOf(flag);
    return i === -1 ? undefined : argv[i + 1];
  };
  const repo = value('--repo') || process.env.GITHUB_REPOSITORY || 'pbakaus/impeccable';
  const environment = value('--environment') || 'release';
  const result = await checkReleaseEnvironment({ repo, environment });
  if (result.ok) {
    console.log(`✓ environment '${environment}' on ${repo} requires ${result.reviewers.length} reviewer(s): ${result.reviewers.join(', ')}`);
    return 0;
  }
  if (process.env.GITHUB_ACTIONS === 'true') {
    console.error(`::error::${result.reason}`);
  } else {
    console.error(`✗ ${result.reason}`);
  }
  return 1;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().then(
    (code) => process.exit(code),
    (err) => {
      console.error(`check-release-environment: ${err.message}`);
      process.exit(1);
    },
  );
}
