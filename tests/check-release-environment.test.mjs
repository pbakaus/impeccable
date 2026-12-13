import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { verifyReleaseEnvironment, checkReleaseEnvironment } from '../scripts/check-release-environment.mjs';

describe('verifyReleaseEnvironment (REN-3447)', () => {
  it('passes when required_reviewers lists a User reviewer', () => {
    const r = verifyReleaseEnvironment({
      name: 'release',
      protection_rules: [
        { type: 'branch_policy' },
        {
          type: 'required_reviewers',
          reviewers: [{ type: 'User', reviewer: { login: 'pbakaus', id: 43004 } }],
        },
      ],
    });
    assert.equal(r.ok, true);
    assert.deepEqual(r.reviewers, ['pbakaus']);
  });

  it('passes when required_reviewers lists a Team reviewer', () => {
    const r = verifyReleaseEnvironment({
      name: 'release',
      protection_rules: [
        {
          type: 'required_reviewers',
          reviewers: [{ type: 'Team', reviewer: { slug: 'maintainers' } }],
        },
      ],
    });
    assert.equal(r.ok, true);
    assert.deepEqual(r.reviewers, ['maintainers']);
  });

  it('refuses an environment with empty protection_rules (unprotected auto-created environment)', () => {
    const r = verifyReleaseEnvironment({ name: 'release', protection_rules: [] });
    assert.equal(r.ok, false);
    assert.match(r.reason, /no required_reviewers/);
  });

  it('refuses required_reviewers with an empty reviewers array', () => {
    const r = verifyReleaseEnvironment({
      name: 'release',
      protection_rules: [{ type: 'required_reviewers', reviewers: [] }],
    });
    assert.equal(r.ok, false);
    assert.match(r.reason, /no required_reviewers/);
  });

  it('refuses when only non-reviewer protection rules exist', () => {
    const r = verifyReleaseEnvironment({
      name: 'release',
      protection_rules: [{ type: 'wait_timer', wait_timer: 5 }, { type: 'branch_policy' }],
    });
    assert.equal(r.ok, false);
    assert.match(r.reason, /no required_reviewers/);
  });

  it('refuses malformed payloads', () => {
    assert.equal(verifyReleaseEnvironment(null).ok, false);
    assert.equal(verifyReleaseEnvironment({}).ok, false);
  });
});

describe('checkReleaseEnvironment (REN-3447)', () => {
  it('sends Bearer authorization to api.github.com and passes on valid required_reviewers', async () => {
    let seenUrl = null;
    let seenHeaders = null;
    const fetchImpl = async (url, init) => {
      seenUrl = url;
      seenHeaders = init.headers;
      return {
        ok: true,
        status: 200,
        json: async () => ({
          protection_rules: [
            { type: 'required_reviewers', reviewers: [{ type: 'User', reviewer: { login: 'pbakaus' } }] },
          ],
        }),
      };
    };
    const r = await checkReleaseEnvironment({ repo: 'pbakaus/impeccable', environment: 'release', token: 'ghs_test', fetchImpl });
    assert.equal(r.ok, true);
    assert.deepEqual(r.reviewers, ['pbakaus']);
    assert.equal(seenUrl, 'https://api.github.com/repos/pbakaus/impeccable/environments/release');
    assert.equal(seenHeaders.authorization, 'Bearer ghs_test');
  });

  it('fails closed on 404, 403, network failure, and invalid JSON', async () => {
    const notFound = await checkReleaseEnvironment({
      repo: 'pbakaus/impeccable',
      fetchImpl: async () => ({ ok: false, status: 404 }),
    });
    assert.equal(notFound.ok, false);
    assert.match(notFound.reason, /does not exist/);

    const forbidden = await checkReleaseEnvironment({
      repo: 'pbakaus/impeccable',
      fetchImpl: async () => ({ ok: false, status: 403 }),
    });
    assert.equal(forbidden.ok, false);
    assert.match(forbidden.reason, /HTTP 403/);

    const networkErr = await checkReleaseEnvironment({
      repo: 'pbakaus/impeccable',
      fetchImpl: async () => { throw new Error('ECONNRESET'); },
    });
    assert.equal(networkErr.ok, false);
    assert.match(networkErr.reason, /ECONNRESET/);

    const badJson = await checkReleaseEnvironment({
      repo: 'pbakaus/impeccable',
      fetchImpl: async () => ({ ok: true, status: 200, json: async () => { throw new SyntaxError('bad json'); } }),
    });
    assert.equal(badJson.ok, false);
    assert.match(badJson.reason, /invalid JSON/);
  });

  it('rejects invalid repo or environment names without making network calls', async () => {
    let called = false;
    const fetchImpl = async () => { called = true; return { ok: true, status: 200, json: async () => ({}) }; };
    assert.equal((await checkReleaseEnvironment({ repo: 'bad repo', fetchImpl })).ok, false);
    assert.equal((await checkReleaseEnvironment({ repo: 'pbakaus/impeccable', environment: '../other', fetchImpl })).ok, false);
    assert.equal(called, false);
  });
});
