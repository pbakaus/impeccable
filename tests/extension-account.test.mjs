import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

import { CLIENT_ID, PRODUCTION, authorizeUrl, challengeFor, issuerAllowed, readCallback, readMetadata } from '../extension/account/flow.js';
import { ME_BACKOFF_FIRST_MS, ME_BACKOFF_MAX_MS, OFFER_DEADLINE_MS, createSession, idbStore } from '../extension/account/session.js';

const ISSUER = PRODUCTION;
const REDIRECT = 'https://ext.chromiumapp.org/callback';
const META = {
  issuer: ISSUER,
  authorization_endpoint: 'https://app.impeccable.style/app/oauth/authorize',
  token_endpoint: `${ISSUER}/oauth/token`,
  revocation_endpoint: `${ISSUER}/oauth/revoke`,
  // A server that offers sign-in, as staging does; the off and missing cases are tested on their own.
  impeccable_sign_in_open: true,
};
const json = (status, body, headers = {}) => ({
  status,
  ok: status >= 200 && status < 300,
  headers: { get: (name) => headers[String(name).toLowerCase()] ?? null },
  json: async () => body,
});

describe('account sign-in flow', () => {
  it('asks for a code with an S256 challenge of its verifier, for the extension resource', async () => {
    const url = new URL(authorizeUrl({ endpoint: META.authorization_endpoint, issuer: ISSUER, redirectUri: REDIRECT, state: 's1', challenge: await challengeFor('verifier') }));
    const q = Object.fromEntries(url.searchParams);
    assert.deepEqual(
      { client: q.client_id, method: q.code_challenge_method, challenge: q.code_challenge, resource: q.resource, redirect: q.redirect_uri, state: q.state, type: q.response_type },
      { client: CLIENT_ID, method: 'S256', challenge: 'iMnq5o6zALKXGivsnlom_0F5_WYda32GHkxlV7mq7hQ', resource: `${ISSUER}/extension/v1`, redirect: REDIRECT, state: 's1', type: 'code' },
    );
  });

  // The store reviewer's sign-in: the same request, sent to the server's reviewer page beside its token door only when
  // asked; the server decides whether to take it.
  it('asks for the reviewer’s sign-in only when told to', async () => {
    const asked = (reviewer) => new URL(authorizeUrl({ endpoint: META.authorization_endpoint, issuer: ISSUER, redirectUri: REDIRECT, state: 's1', challenge: 'c', ...(reviewer === undefined ? {} : { reviewer }) }));
    const door = (url) => `${url.origin}${url.pathname}`;
    assert.deepEqual([door(asked(undefined)), door(asked(false)), door(asked(true)), asked(true).searchParams.get('client_id'), asked(true).searchParams.get('code_challenge_method')],
      [META.authorization_endpoint, META.authorization_endpoint, `${ISSUER}/oauth/reviewer`, CLIENT_ID, 'S256']);
  });

  const back = (query) => `${REDIRECT}?${new URLSearchParams(query)}`;
  const good = { code: 'code-0123456789', state: 's1', iss: ISSUER };
  for (const [label, returned, why] of [
    ['another state', back({ ...good, state: 's2' }), 'state'],
    ['no state', back({ code: good.code, iss: ISSUER }), 'state'],
    ['another issuer', back({ ...good, iss: 'https://evil.example' }), 'iss'],
    ['no issuer', back({ code: good.code, state: 's1' }), 'iss'],
    ['no code', back({ state: 's1', iss: ISSUER }), 'code'],
    ['a malformed code', back({ ...good, code: 'a b' }), 'code'],
    ['a refusal', back({ state: 's1', iss: ISSUER, error: 'access_denied' }), 'denied'],
    ['another callback', `https://evil.chromiumapp.org/callback?${new URLSearchParams(good)}`, 'callback'],
    ['another path', `${REDIRECT}/more?${new URLSearchParams(good)}`, 'callback'],
    ['a name before the host', `${REDIRECT.replace('https://', 'https://evil@')}?${new URLSearchParams(good)}`, 'callback'],
    ...['code', 'state', 'iss'].map((key) => [`${key} twice`, `${back(good)}&${key}=${encodeURIComponent(good[key])}`, 'repeated']),
  ]) {
    it(`refuses a callback with ${label}`, () => {
      assert.deepEqual(readCallback(returned, { redirectUri: REDIRECT, state: 's1', issuer: ISSUER }), { ok: false, why });
    });
  }

  it('takes a callback with our state, issuer and a code', () => {
    assert.deepEqual(readCallback(back(good), { redirectUri: REDIRECT, state: 's1', issuer: ISSUER }), { ok: true, code: good.code });
  });

  it('takes a server only on its own word, its own origin and its paired sign-in dialog', () => {
    assert.ok(readMetadata(META, ISSUER));
    assert.equal(readMetadata({ ...META, issuer: 'https://other.example' }, ISSUER), null);
    assert.equal(readMetadata({ ...META, token_endpoint: 'https://evil.example/token' }, ISSUER), null);
    assert.equal(readMetadata({ ...META, authorization_endpoint: 'https://evil.example/app/oauth/authorize' }, ISSUER), null);
    assert.ok(readMetadata({ ...META, issuer: 'http://api.localhost:8787', authorization_endpoint: 'http://app.localhost:8787/app/oauth/authorize', token_endpoint: 'http://api.localhost:8787/oauth/token', revocation_endpoint: 'http://api.localhost:8787/oauth/revoke' }, 'http://api.localhost:8787'));
  });

  // An unknown scope fails the sign-in: the one that starts walks is asked for once the server lists it.
  for (const [listed, scope] of [
    [undefined, 'account:read personas:read'],
    [['account:read', 'personas:read', 'outings:start'], 'account:read personas:read outings:start'],
    [['account:read', 'personas:read', 'personas:create', 'outings:start'], 'account:read personas:read outings:start personas:create'],
  ]) {
    it(`asks for ${scope}`, () => { assert.equal(readMetadata({ ...META, scopes_supported: listed }, ISSUER).scope, scope); });
  }

  for (const [issuer, unpacked, allowed] of [
    [PRODUCTION, false, true],
    ['https://api.impeccable-staging.style', false, false],
    ['https://api.impeccable-staging.style', true, true],
    ['http://api.localhost:8787', true, true],
    ['http://localhost:8787', true, false],
    ['https://evil.example', true, false],
  ]) {
    it(`${allowed ? 'signs in' : 'never signs in'} to ${issuer} from a ${unpacked ? 'build loaded unpacked' : 'store build'}`, () => {
      assert.equal(issuerAllowed(issuer, unpacked), allowed);
    });
  }
});

// A session on stand-in servers and disk: every request it sends, in order. `issuers` are the servers that answer;
// `use` is the one in use, which a test may change mid-way.
const LOCAL = 'http://api.localhost:8787';
const metaOf = (at) => ({ ...META, issuer: at, authorization_endpoint: `${at.replace('api.', 'app.')}/app/oauth/authorize`, token_endpoint: `${at}/oauth/token`, revocation_endpoint: `${at}/oauth/revoke` });
// `offered`: the server's `impeccable_sign_in_open`, 'missing' to leave the field out, or 'retired' for only the CLIs'
// install pitch (`impeccable_sign_in_offered: true`, REN-3177); `stalls`: its metadata
// never answers.
function harness({ grant = null, metaStatus = 200, offered = true, extSignIn, stalls = false, launched, issuers = [ISSUER], gated = true, codeRefused = false, scopes } = {}) {
  const sent = [];
  const disk = new Map(grant ? [[grant.issuer, grant]] : []);
  const backoffDisk = new Map();
  const gates = [];
  // The token server's books: refresh tokens it takes (one just used it takes again, as the real one does for a
  // while), and those it was told to end.
  const live = new Set(grant ? [grant.refresh] : []);
  const ended = [];
  // How the revocation door answers, which a test may change.
  const revoking = { status: 200 };
  let issued = 0;
  // Live's door answers its first request as stale, as the server does for a token that expired on the way.
  let liveAsked = 0;
  const server = {};
  for (const at of issuers) {
    const { impeccable_sign_in_open: _, ...rest } = metaOf(at);
    const meta = {
      ...(offered === 'retired' ? { ...rest, impeccable_sign_in_offered: true } : offered === 'missing' ? rest : { ...rest, impeccable_sign_in_open: offered }),
      ...(typeof extSignIn === 'boolean' ? { impeccable_extension_sign_in: extSignIn } : {}),
      ...(scopes ? { scopes_supported: scopes } : {}),
    };
    const issue = () => { issued += 1; live.add(`refresh-${at}-${issued}`); return json(200, { token_type: 'Bearer', access_token: `access-${at}-${issued}`, refresh_token: `refresh-${at}-${issued}`, expires_in: 900 }); };
    Object.assign(server, {
      [`${at}/.well-known/oauth-authorization-server`]: () => (stalls ? new Promise(() => {}) : json(metaStatus, meta)),
      [meta.token_endpoint]: (init) => {
        const body = new URLSearchParams(String(init.body));
        if (body.get('grant_type') === 'refresh_token' && !live.has(body.get('refresh_token'))) return json(400, { error: 'invalid_grant' });
        if (codeRefused && body.get('grant_type') === 'authorization_code') return json(400, { error: 'invalid_grant' });
        return gated ? new Promise((resolve) => gates.push(() => resolve(issue()))) : issue();
      },
      [meta.revocation_endpoint]: (init) => {
        if (revoking.status !== 200) return json(revoking.status, revoking.body ?? {});
        const token = new URLSearchParams(String(init.body)).get('token'); live.delete(token); ended.push(token); return json(200, {});
      },
      [`${at}/extension/v1/me`]: (init) => (init.headers?.authorization ? json(200, { email: 'mira@example.com', name: 'Mira', pro: true }) : json(401, {})),
      [`${at}/extension/v1/setup`]: () => json(200, { places: [{ kind: 'loop', state: 'on' }] }),
      [`${at}/extension/v1/personas?can=hears`]: () => json(200, { personas: [] }),
      [`${at}/extension/v1/live/variants`]: () => json(liveAsked++ === 0 ? 401 : 200, {}),
    });
  }
  const state = { use: issuers[0], now: 0 };
  const store = { get: async (key) => disk.get(key) ?? null, set: async (key, value) => { disk.set(key, value); }, clear: async (key) => { disk.delete(key); } };
  const backoff = { get: async (key) => backoffDisk.get(key) ?? null, set: async (key, value) => { backoffDisk.set(key, value); }, clear: async (key) => { backoffDisk.delete(key); } };
  const answer = launched ?? (async (url) => `${REDIRECT}?code=code-0123456789&state=${new URL(url).searchParams.get('state')}&iss=${encodeURIComponent(state.use)}`);
  // A worker: `dies` names the step (a request's address, or `launch`) at which Chrome ends it. A request it dies on
  // reaches the server; its answer never comes back.
  const boot = ({ dies = () => false } = {}) => {
    const never = new Promise(() => {});
    const fetch = async (url, init = {}) => {
      sent.push({ url, body: init.body ? String(init.body) : '', auth: init.headers?.authorization ?? '', key: init.headers?.['idempotency-key'] ?? '', redirect: init.redirect, at: disk.has(state.use) ? 'kept' : 'none' });
      if (!server[url]) throw new TypeError('network');
      const answered = server[url](init);
      return dies(url) ? never : answered;
    };
    return createSession({ fetch, store, backoff, issuer: () => state.use, redirectUri: REDIRECT, now: () => state.now, launch: (url) => (dies('launch') ? never : answer(url)) });
  };
  const open = () => { for (const go of gates.splice(0)) go(); };
  return { session: boot(), boot, sent, disk, open, state, live, ended, revoking, server };
}
const kept = (at = ISSUER, refresh = 'refresh-0') => ({ state: 'signed-in', issuer: at, resource: `${at}/extension/v1`, client: CLIENT_ID, refresh, retire: [] });
const settle = () => new Promise((resolve) => setTimeout(resolve, 5));
/** IndexedDB over `records`, as Chrome runs it: a request succeeds, then its transaction commits, or aborts (and keeps nothing) while `disk.aborts`. */
const fakeIndexedDB = (records, disk = {}) => {
  const later = (fn) => { setTimeout(fn); };
  const transaction = () => {
    const tx = {};
    const ask = (value) => {
      const req = {};
      later(() => { req.result = value(); req.onsuccess?.(); later(() => (disk.aborts ? tx.onabort?.() : tx.oncomplete?.())); });
      return req;
    };
    const unlessAborted = (change) => () => { if (!disk.aborts) change(); };
    tx.objectStore = () => ({ get: (key) => ask(() => records.get(key)), put: (value, key) => ask(unlessAborted(() => records.set(key, value))), delete: (key) => ask(unlessAborted(() => records.delete(key))) });
    return tx;
  };
  return { open() { const req = {}; later(() => { req.result = { createObjectStore() {}, close() {}, transaction }; req.onsuccess(); }); return req; } };
};

describe('account session', () => {
  // Sign-in availability comes from OAuth metadata (`impeccable_extension_sign_in`, falling back to
  // `impeccable_sign_in_open`) with zero unauthenticated `/extension/v1/me` probes.
  for (const [label, metaStatus, offered, extSignIn, available] of [
    ['metadata 200 with sign-in open', 200, true, undefined, true],
    ['metadata 200 with extension sign-in explicitly off', 200, true, false, false],
    ['metadata 200 with extension sign-in explicitly on', 200, false, true, true],
    ['metadata 200 with the offer off', 200, false, undefined, false],
    ['metadata 200 and no word on the offer', 200, 'missing', undefined, false],
    ['metadata 200 and only the CLIs\' install pitch on', 200, 'retired', undefined, false],
    ['metadata 404', 404, true, undefined, false],
    ['metadata 503', 503, true, undefined, null],
    ['no answer', null, true, undefined, null],
  ]) {
    it(`takes ${label} as sign-in ${available ? 'on offer' : available === false ? 'off' : 'not known'} without probing /me`, async () => {
      const { session, sent } = harness({ metaStatus: metaStatus ?? 404, offered, extSignIn });
      if (metaStatus === null) sent.push = () => { throw new TypeError('offline'); };
      assert.equal(await session.available(), available);
      assert.equal(sent.filter((s) => s.url.includes('/extension/v1/me')).length, 0, 'never probes /extension/v1/me');
    });
  }

  it('backs off /me in minutes (honoring Retry-After and surviving worker restart) on repeated 401s and clears on sign-in', async () => {
    const { session, boot, sent, server, state } = harness({ grant: kept(), gated: false });
    let retryAfter = '300';
    server[`${ISSUER}/extension/v1/me`] = () => json(401, {}, retryAfter ? { 'retry-after': retryAfter } : {});

    // First 401 (after refresh retry) respects Retry-After: 300 (5 minutes) instead of retrying immediately.
    assert.equal(await session.me(), null);
    const afterFirst = sent.filter((s) => s.url === `${ISSUER}/extension/v1/me`).length;
    assert.equal(afterFirst, 2, 'initial attempt + one refresh retry');

    // Repeated calls within 5 minutes — even across a simulated MV3 worker restart — send zero /me requests.
    state.now += 4 * 60_000;
    assert.equal(await session.me(), null);
    const restarted = boot();
    assert.equal(await restarted.me(), null);
    assert.equal(sent.filter((s) => s.url === `${ISSUER}/extension/v1/me`).length, afterFirst, 'zero /me calls during Retry-After cooldown across restart');

    // After 5 minutes, next 401 without Retry-After backs off exponentially (2m * 2^1 = 4m, then 8m, capped at 60m).
    retryAfter = '';
    state.now += 2 * 60_000;
    assert.equal(await restarted.me(), null);
    const afterSecond = sent.filter((s) => s.url === `${ISSUER}/extension/v1/me`).length;
    assert.equal(afterSecond, afterFirst + 2);
    state.now += ME_BACKOFF_FIRST_MS * 2 - 1000;
    assert.equal(await restarted.me(), null);
    assert.equal(sent.filter((s) => s.url === `${ISSUER}/extension/v1/me`).length, afterSecond, 'still cooling down at 4m - 1s');

    // A fresh sign-in clears backoff immediately and restores /me.
    server[`${ISSUER}/extension/v1/me`] = () => json(200, { email: 'mira@example.com', name: 'Mira', pro: true });
    assert.equal((await restarted.signIn()).ok, true);
    const me = await restarted.me();
    assert.equal(me?.email, 'mira@example.com');
    assert.ok(ME_BACKOFF_FIRST_MS >= 60_000 && ME_BACKOFF_MAX_MS <= 60 * 60_000, 'backoff bounds stay in minutes');
  });

  it('stops calling /me after a revoked grant signs out locally until the person signs in again', async () => {
    const { session, sent, live, server } = harness({ grant: kept(), gated: false });
    live.clear();
    server[`${ISSUER}/extension/v1/me`] = () => json(401, {}, { 'retry-after': '300' });
    assert.equal(await session.me(), null);
    assert.equal(await session.signedIn(), false, 'invalid_grant signed out locally');
    const before = sent.length;
    assert.equal(await session.me(), null);
    assert.equal(await session.me(), null);
    assert.equal(sent.length, before, 'zero network calls while signed out');
  });

  // A server that never says whether it offers sign-in reads as not known once the deadline passes, so the panel leaves
  // loading for Scan rather than waiting on it, and asks again.
  it('takes metadata that never answers as sign-in not known, at the deadline', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { session } = harness({ stalls: true });
    let answer;
    const asked = session.available().then((value) => { answer = value; });
    for (let i = 0; i < 5; i += 1) await Promise.resolve();
    t.mock.timers.tick(OFFER_DEADLINE_MS);
    await asked;
    assert.equal(answer, null);
  });

  // Catches a write said saved before its transaction committed: a rotated refresh token, or a sign-out, lost to an abort.
  it('says an account record is saved only once the disk committed it', async () => {
    const was = globalThis.indexedDB;
    const records = new Map();
    const disk = { aborts: true };
    globalThis.indexedDB = fakeIndexedDB(records, disk);
    try {
      // A server the account worker's own start, still under way, never writes for.
      const at = 'https://disk.example';
      const store = idbStore();
      await assert.rejects(store.set(at, kept(at)));
      disk.aborts = false;
      assert.equal(await store.get(at), null);
      await store.set(at, kept(at));
      assert.deepEqual(await store.get(at), kept(at));
    } finally {
      globalThis.indexedDB = was;
    }
  });

  it('sends each Live request with a key of its own, the same on its retry after a stale token', async () => {
    const { session, sent, open } = harness({ grant: kept() });
    const ask = async () => {
      const answer = session.live('/live/variants', { action: 'bolder' });
      for (let i = 0; i < 4; i++) { await settle(); open(); }
      return answer;
    };
    assert.equal((await ask())?.status, 200);
    assert.equal((await ask())?.status, 200);
    const keys = sent.filter((r) => r.url === `${ISSUER}/extension/v1/live/variants`).map((r) => r.key);
    assert.equal(keys.length, 3);
    assert.match(keys[0], /^[\w-]{8,128}$/);
    assert.equal(keys[1], keys[0], 'the retry after the stale token kept its key');
    assert.notEqual(keys[2], keys[0], 'a second request reused the first one\'s key');
  });

  // Catches the server's time left dropped on the way in, or one taken that no deadline could be.
  it('reads the time left the server sends with a waiting journey and with the answer it polls, only as a count of ms', async () => {
    const { session, server, open } = harness({ grant: kept() });
    const row = (id, left) => ({ id, page: `https://app.impeccable.style/app/acme/outings/${id}`, persona: 'Dana', site: 'shop.example.com', task: 'Buy a mug.', url: 'https://shop.example.com/', left });
    server[`${ISSUER}/extension/v1/waiting?auto=1&grants=1&q=1`] = () => json(200, { journeys: [row('o7', 240_000), row('o8', -5), row('o9', '240000')] });
    const answers = [json(200, { answer: null, left: 180_000 }), json(200, { answer: null, left: 'soon' })];
    server[`${ISSUER}/extension/v1/journeys/o7/answer`] = () => answers.shift();
    const ask = async (call) => { const answer = call(); for (let i = 0; i < 4; i++) { await settle(); open(); } return answer; };
    const listed = await ask(() => session.waiting({ auto: true }));
    assert.deepEqual([listed.map((j) => j.left ?? null), await ask(() => session.answer('o7')), await ask(() => session.answer('o7'))], [[240_000, null, null], { ok: true, answer: null, left: 180_000 }, { ok: true, answer: null }]);
  });

  // Remote approvals: the person's grant on a waiting journey, and their Yes/No, given where the journey was started.
  it('reads a waiting journey’s grant only as once or always for a site, and the Yes or No given where it was started', async () => {
    const { session, server, open } = harness({ grant: kept() });
    const row = (id, grant) => ({ id, page: `https://app.impeccable.style/app/acme/outings/${id}`, persona: 'Dana', site: 'shop.example.com', task: 'Buy a mug.', url: 'https://shop.example.com/', grant });
    server[`${ISSUER}/extension/v1/waiting?auto=1&grants=1&q=1`] = () => json(200, { journeys: [
      row('o7', { allow: 'once', origin: 'https://shop.example.com', from: 'chat', by: 'u1', at: '2026-12-14T11:00:00Z' }),
      row('o8', { allow: 'forever', origin: 'https://shop.example.com' }),
      row('o9', { allow: 'always' }),
      // Past the oldest three: only one allowed for its own start is read.
      row('o10', null),
      row('o11', { allow: 'always', origin: 'https://shop.example.com', from: 'terminal' }),
      row('o12', { allow: 'once', origin: 'https://elsewhere.example.com' }),
    ] });
    const answers = [
      // A continue after a sign-in rides the poll beside the answer: only for a site named by its origin alone.
      json(200, { answer: { step: 4, ask: 'send', question: 'Submit "Continue"', value: 'yes', q: 'q-continue-1', from: 'chat', at: '2026-12-14T11:01:00Z' }, continue: { origin: 'https://accounts.example.com', from: 'chat', at: '2026-12-14T11:02:00Z' } }),
      json(200, { answer: null, continue: { origin: 'https://accounts.example.com/login', at: '2026-12-14T11:02:00Z' } }),
      json(503, { error: 'unread' }),
      // Refused again after a fresh token: asked no more, as for a journey that isn't there.
      json(401, {}),
      json(401, {}),
      json(404, { error: 'not-found' }),
      // A stale token while the token server fails for a moment: asked again. Then a sign-in it ended: asked no more.
      json(401, {}),
    ];
    server[`${ISSUER}/extension/v1/journeys/o7/answer`] = () => answers.shift();
    const ask = async (call) => { const answer = call(); for (let i = 0; i < 4; i++) { await settle(); open(); } return answer; };
    const listed = await ask(() => session.waiting({ auto: true }));
    assert.deepEqual(listed.map((j) => [j.id, j.grant ?? null]), [['o7', { allow: 'once', origin: 'https://shop.example.com' }], ['o8', null], ['o9', null], ['o11', { allow: 'always', origin: 'https://shop.example.com' }]]);
    const asked = [];
    for (let n = 0; n < 5; n++) asked.push(await ask(() => session.answer('o7')));
    const token = `${ISSUER}/oauth/token`;
    const issues = server[token];
    server[token] = () => json(503, {});
    asked.push(await ask(() => session.answer('o7')));
    server[token] = () => json(400, { error: 'invalid_grant' });
    asked.push(await ask(() => session.answer('o7')));
    server[token] = issues;
    assert.deepEqual(asked, [
      { ok: true, answer: { ask: 'send', question: 'Submit "Continue"', value: 'yes', q: 'q-continue-1' }, carryOn: { origin: 'https://accounts.example.com', at: '2026-12-14T11:02:00Z' } },
      { ok: true, answer: null },
      { ok: false },
      { ok: false, gone: true },
      { ok: false, gone: true },
      { ok: false },
      { ok: false, gone: true },
    ]);
    assert.equal(answers.length, 0);
  });

  it('refreshes once for callers that ask at the same time', async () => {
    const { session, sent, open } = harness({ grant: kept() });
    const asked = Promise.all([session.me(), session.me(), session.me()]);
    await settle();
    open();
    const answers = await asked;
    assert.deepEqual(answers.map((me) => me?.email), ['mira@example.com', 'mira@example.com', 'mira@example.com']);
    assert.equal(sent.filter((r) => r.url === META.token_endpoint).length, 1);
  });

  it('sends nothing of one server’s sign-in to another, even mid-refresh, and never follows a redirect with a token', async () => {
    const { session, sent, open, state, disk } = harness({ issuers: [ISSUER, LOCAL] });
    const signingIn = session.signIn();
    await settle();
    open();
    assert.deepEqual(await signingIn, { ok: true });
    // A refresh for the first server is under way when the server in use changes.
    state.now = 3_600_000;
    const late = session.me();
    await settle();
    state.use = LOCAL;
    open();
    assert.equal(await late, null, 'the first server’s answer is handed to nobody');
    const meanwhile = Promise.all([session.me(), session.personas(), session.signedIn(), session.signOut(), session.available()]);
    await settle();
    assert.deepEqual((await meanwhile).slice(0, 3), [null, null, false]);
    const second = session.signIn();
    await settle();
    open();
    assert.deepEqual(await second, { ok: true });
    assert.equal((await session.me())?.email, 'mira@example.com');
    // Every token the first server gave out (they name it), and everything the second one was sent.
    const words = (r) => [...new URLSearchParams(r.body).values(), r.auth.replace(/^Bearer /, '')];
    assert.ok(sent.filter((r) => r.url.startsWith(ISSUER)).flatMap(words).some((word) => word.startsWith(`refresh-${ISSUER}`)), 'the first server’s refresh token was used');
    assert.ok(sent.some((r) => r.url.startsWith(LOCAL)), 'the second server was asked');
    assert.deepEqual(sent.filter((r) => r.url.startsWith(LOCAL)).flatMap(words).filter((word) => word.includes(ISSUER)), []);
    assert.equal(disk.get(ISSUER)?.issuer, ISSUER, 'the first server’s sign-in is kept for it alone');
    assert.deepEqual(sent.filter((r) => (r.auth || /token=|refresh_token=|code=/.test(r.body)) && r.redirect !== 'error'), []);
  });

  // Chrome ends the worker at each step of signing in, refreshing and signing out; the next worker starts from the
  // disk. `then` is what the next worker finds: signed in or not, and whether the server still takes the grant.
  const TOKEN = META.token_endpoint;
  const REVOKE = META.revocation_endpoint;
  for (const [label, grant, act, dies, after] of [
    ['with the sign-in window open', null, 'signIn', 'launch', { signedIn: false }],
    ['as the code is traded for tokens', null, 'signIn', TOKEN, { signedIn: false }],
    ['as the refresh token is traded', kept(), 'me', TOKEN, { signedIn: true, refreshes: true }],
    ['once the new refresh token is kept', kept(), 'me', `${ISSUER}/extension/v1/me`, { signedIn: true, refreshes: true }],
    ['as the server is told of a sign-out', kept(), 'signOut', REVOKE, { signedIn: false, ended: true }],
    ['before the server is told of a sign-out', kept(), 'signOut', `${ISSUER}/.well-known/oauth-authorization-server`, { signedIn: false, ended: true }],
  ]) {
    it(`starts again from the disk when the worker is ended ${label}`, async () => {
      const h = harness({ grant, gated: false });
      h.state.now = 3_600_000;
      const first = h.boot({ dies: (step) => step === dies });
      void first[act]();
      await settle();
      if (dies === `${ISSUER}/extension/v1/me`) assert.notEqual(h.disk.get(ISSUER).refresh, 'refresh-0', 'the new refresh token is on disk before it is used');
      if (act === 'signOut') assert.equal(await first.signedIn(), false, 'signed out at once, before the server answers');
      const next = h.boot();
      await next.recover();
      await settle();
      assert.equal(await next.signedIn(), after.signedIn);
      if (after.refreshes) assert.equal((await next.me())?.email, 'mira@example.com', 'the next worker refreshes and reads');
      if (after.ended) assert.deepEqual(h.ended.filter((token) => token === 'refresh-0').length > 0, true, 'the server was told to end the grant');
      if (!after.signedIn) assert.equal(h.disk.size, 0, 'and nothing is left on disk');
    });
  }

  it('signs out at once offline, and tells the server on a later start', async () => {
    const h = harness({ grant: kept(), gated: false });
    const offline = h.boot({ dies: () => true });
    await offline.signOut();
    assert.equal(await offline.signedIn(), false);
    assert.deepEqual(h.ended, []);
    await h.boot().recover();
    await settle();
    assert.deepEqual([h.ended, h.disk.size], [['refresh-0'], 0]);
  });

  it('takes a sign-in window back only for the sign-in still waiting', async () => {
    const windows = [];
    const h = harness({ gated: false, launched: (url) => new Promise((resolve) => windows.push(() => resolve(`${REDIRECT}?code=code-0123456789&state=${new URL(url).searchParams.get('state')}&iss=${encodeURIComponent(ISSUER)}`))) });
    const first = h.session.signIn();
    await settle();
    const second = h.session.signIn();
    await settle();
    windows[0]();
    assert.deepEqual(await first, { ok: false, why: 'pending' });
    assert.equal(h.sent.some((r) => r.url === META.token_endpoint), false, 'its code is never traded');
    windows[1]();
    assert.deepEqual(await second, { ok: true });
  });

  // Signing in again while signed in adds a scope (Live's `live:generate`): the kept grant stays until a new one
  // replaces it, and the replaced one is ended at the server.
  const backWith = (query) => async (url) => `${REDIRECT}?${new URLSearchParams({ state: new URL(url).searchParams.get('state'), iss: ISSUER, ...query })}`;
  for (const [label, launched, after, codeRefused = false] of [
    ['comes back: the new grant replaces the kept one, which the server is told to end', undefined, { ok: true, ended: ['refresh-0'] }],
    ['is closed: the kept grant stays', async () => { throw new Error('The user did not approve access.'); }, { ok: false, why: 'cancelled', refresh: 'refresh-0', ended: [] }],
    ['is refused: the kept grant stays', backWith({ error: 'access_denied' }), { ok: false, why: 'denied', refresh: 'refresh-0', ended: [] }],
    ['fails at the token trade: the kept grant stays, and nothing is ended', undefined, { ok: false, why: 'token', refresh: 'refresh-0', ended: [] }, true],
  ]) {
    it(`signs in over a kept grant that ${label}`, async () => {
      const h = harness({ grant: kept(), gated: false, launched, codeRefused });
      const answer = await h.session.signIn();
      await settle();
      assert.deepEqual(answer, after.ok ? { ok: true } : { ok: false, why: after.why });
      assert.equal(await h.session.signedIn(), true);
      const record = h.disk.get(ISSUER);
      assert.equal('pending' in record, false);
      if (after.refresh) assert.equal(record.refresh, after.refresh);
      else assert.notEqual(record.refresh, 'refresh-0');
      assert.deepEqual(h.ended, after.ended);
    });
  }

  it('holds the scopes it asked for when the token answer says nothing of scope', async () => {
    const h = harness({ gated: false, scopes: ['account:read', 'personas:read', 'live:generate'] });
    assert.deepEqual(await h.session.signIn(), { ok: true });
    assert.equal(await h.session.holds('live:generate'), true);
  });

  it('keeps a token to end until the server says it ended: asked again later after a 429, and dropped on a final refusal', async () => {
    const h = harness({ grant: kept(), gated: false });
    h.revoking.status = 429;
    await h.session.signOut();
    await settle();
    assert.deepEqual(h.disk.get(ISSUER)?.retire, ['refresh-0'], 'a 429 keeps it');
    h.revoking.status = 200;
    h.session.retry();
    await settle();
    assert.deepEqual(h.ended, [], 'not asked again before its wait');
    h.state.now += 30_000;
    h.session.retry();
    await settle();
    assert.deepEqual([h.ended, h.disk.has(ISSUER)], [['refresh-0'], false]);
    const refused = harness({ grant: kept(), gated: false });
    Object.assign(refused.revoking, { status: 400, body: { error: 'unsupported_token_type' } });
    await refused.session.signOut();
    await settle();
    assert.equal(refused.disk.has(ISSUER), false, 'a final refusal ends it');
  });

  it('keeps the grant and the sign-in waiting beside it when a refresh lands while the window is open', async () => {
    let answer;
    const h = harness({ grant: kept(), gated: false, launched: (url) => new Promise((resolve) => {
      answer = () => resolve(`${REDIRECT}?code=code-0123456789&state=${new URL(url).searchParams.get('state')}&iss=${encodeURIComponent(ISSUER)}`);
    }) });
    const signingIn = h.session.signIn();
    await settle();
    assert.equal((await h.session.me())?.email, 'mira@example.com', 'a refresh while the window is open');
    const during = h.disk.get(ISSUER);
    assert.equal(typeof during.pending?.state, 'string');
    assert.notEqual(during.refresh, 'refresh-0');
    assert.equal(await h.session.signedIn(), true);
    answer();
    assert.deepEqual(await signingIn, { ok: true });
    await settle();
    assert.equal('pending' in h.disk.get(ISSUER), false);
    assert.deepEqual(h.ended, [during.refresh], 'the grant the refresh made is the one replaced and ended');
  });

  it('keeps nothing from a sign-in that comes back with the wrong state', async () => {
    const { session, sent, disk } = harness({ launched: async () => `${REDIRECT}?code=code-0123456789&state=other&iss=${encodeURIComponent(ISSUER)}` });
    assert.deepEqual(await session.signIn(), { ok: false, why: 'state' });
    assert.equal(sent.some((r) => r.url === META.token_endpoint), false);
    assert.equal(disk.size, 0);
  });

  it('reads whether Loop is installed from /setup, caches per issuer, and clears on sign-out or sign-in', async () => {
    const OTHER = 'https://api.impeccable-staging.style';
    const setupReply = { [ISSUER]: () => json(200, { places: [{ kind: 'loop', state: 'on' }] }), [OTHER]: () => json(200, { places: [{ kind: 'loop', state: 'off' }] }) };
    const sent = [];
    const disk = new Map([[ISSUER, kept(ISSUER)], [OTHER, kept(OTHER, 'refresh-other')]]);
    const state = { use: ISSUER, now: 1000 };
    const store = { get: async (k) => disk.get(k) ?? null, set: async (k, v) => { disk.set(k, v); }, clear: async (k) => { disk.delete(k); } };
    const session = createSession({
      store, issuer: () => state.use, redirectUri: REDIRECT, now: () => state.now,
      launch: async (url) => `${REDIRECT}?code=code-0123456789&state=${new URL(url).searchParams.get('state')}&iss=${encodeURIComponent(state.use)}`,
      fetch: async (url) => {
        sent.push(url);
        for (const at of [ISSUER, OTHER]) {
          if (url === `${at}/.well-known/oauth-authorization-server`) return json(200, metaOf(at));
          if (url === `${at}/oauth/token`) return json(200, { token_type: 'Bearer', access_token: `acc-${at}`, refresh_token: `ref-${at}`, expires_in: 900 });
          if (url === `${at}/oauth/revoke`) return json(200, {});
          if (url === `${at}/extension/v1/setup`) return setupReply[at]();
        }
        throw new TypeError(`unexpected ${url}`);
      },
    });

    assert.equal(await session.loopInstalled(), true, 'state on -> true');
    assert.equal(await session.loopInstalled(), true, 'cached within TTL');
    assert.equal(sent.filter((u) => u.endsWith('/setup')).length, 1);

    // Quiet also means Loop is installed (signed in, unused recently).
    state.now += 11 * 60_000;
    setupReply[ISSUER] = () => json(200, { places: [{ kind: 'loop', state: 'quiet' }] });
    assert.equal(await session.loopInstalled(), true, 'state quiet -> true');

    // Switching issuer reads the other server's /setup independently.
    state.use = OTHER;
    assert.equal(await session.loopInstalled(), false, 'state off -> false');

    // Unavailable / error returns null and retries after short backoff.
    state.now += 11 * 60_000;
    setupReply[OTHER] = () => json(200, { places: [{ kind: 'loop', state: 'unavailable' }] });
    assert.equal(await session.loopInstalled(), null);
    state.now += 31_000;
    setupReply[OTHER] = () => json(500, {});
    assert.equal(await session.loopInstalled(), null);

    // Sign-out clears cache so a fresh sign-in re-reads /setup immediately.
    state.use = ISSUER;
    setupReply[ISSUER] = () => json(200, { places: [{ kind: 'loop', state: 'off' }] });
    await session.signOut();
    assert.deepEqual(await session.signIn(), { ok: true });
    assert.equal(await session.loopInstalled(), false, 'sign-out + sign-in clears cached setup state');

    // An in-flight /setup read from account A is dropped if the person signs out and into account B on the same issuer.
    let finishAccountA;
    setupReply[ISSUER] = () => new Promise((resolve) => { finishAccountA = () => resolve(json(200, { places: [{ kind: 'loop', state: 'off' }] })); });
    state.now += 11 * 60_000;
    const staleRead = session.loopInstalled();
    await settle();
    await session.signOut();
    setupReply[ISSUER] = () => json(200, { places: [{ kind: 'loop', state: 'on' }] });
    assert.deepEqual(await session.signIn(), { ok: true });
    finishAccountA();
    assert.equal(await staleRead, null, 'stale /setup response from previous account is dropped');
    assert.equal(await session.loopInstalled(), true, 'new account reads its own /setup state cleanly');
  });
});

// A copy loaded from the app's download, which Chrome doesn't update: told when a newer one is out, and sent only to a
// page of our own.
describe('a newer version for a copy Chrome won’t update', async () => {
  const { checkNewer, keptNewer, newerFrom } = await import('../extension/account/update.js');
  const SITE = 'https://impeccable.reviews';
  const API = 'https://api.impeccable.style';
  // As the server sends it: both links on the account's app host, the issuer's pair.
  const APP = 'https://app.impeccable.style';
  // Greptile on #1961: a kept answer is weighed again for the version installed now, so a copy updated in place is told
  // nothing about the version it already is; another server's answer, or a stale one, is nothing to go on.
  it('weighs a kept answer against the version installed now', () => {
    const kept = { issuer: API, at: 1000, latest: { version: '1.5.0.2', url: `${APP}/app/-/extension/download` } };
    const at = { issuer: API, now: 2000, every: 6 * 3600_000, site: SITE };
    assert.deepEqual(keptNewer(kept, { ...at, version: '1.5.0.1' }), { version: '1.5.0.2', link: `${APP}/app/-/extension/download` });
    assert.equal(keptNewer(kept, { ...at, version: '1.5.0.2' }), null, 'updated in place since: nothing to tell');
    assert.equal(keptNewer(kept, { ...at, version: '1.5.0.1', issuer: 'https://api.impeccable-staging.style' }), undefined, 'another server’s');
    assert.equal(keptNewer(kept, { ...at, version: '1.5.0.1', now: 1000 + 6 * 3600_000 }), undefined, 'older than six hours');
  });

  it('says a later version, linking the steps on our own app, else the download, and nowhere else', () => {
    const latest = { version: '1.5.0.2', url: `${APP}/app/-/extension/download`, page: `${APP}/app/-/account?tab=plan#extension` };
    assert.deepEqual(newerFrom(latest, '1.5.0.1', SITE, API), { version: '1.5.0.2', link: `${APP}/app/-/account?tab=plan#extension` });
    assert.deepEqual(newerFrom({ ...latest, page: undefined }, '1.5.0', SITE, API), { version: '1.5.0.2', link: `${APP}/app/-/extension/download` });
    assert.deepEqual(newerFrom({ ...latest, page: 'https://app.impeccable-staging.style/app/-/account' }, '1.5.0', 'https://impeccable-staging.style', 'https://api.impeccable-staging.style'), { version: '1.5.0.2', link: 'https://app.impeccable-staging.style/app/-/account' }, 'staging’s pair');
    assert.deepEqual(newerFrom({ ...latest, page: 'http://app.localhost:8794/app/-/account' }, '1.5.0', 'http://localhost:8794', 'http://api.localhost:8794'), { version: '1.5.0.2', link: 'http://app.localhost:8794/app/-/account' }, 'this machine’s pair');
    assert.equal(newerFrom({ ...latest, page: 'https://app.impeccable-staging.style/x', url: undefined }, '1.0', SITE, API), null, 'never another server’s app');
    assert.equal(newerFrom(latest, '1.5.0.2', SITE, API), null, 'the same version');
    assert.equal(newerFrom(latest, '1.10.0', SITE, API), null, 'an older one, by number not text');
    assert.equal(newerFrom({ ...latest, page: 'https://evil.example/steps', url: 'https://evil.example/x.zip' }, '1.0', SITE, API), null, 'never off our own hosts');
    assert.equal(newerFrom({ ...latest, version: '2.0 beta' }, '1.0', SITE, API), null, 'a version that isn’t one');
    assert.equal(newerFrom(null, '1.0', SITE, API), null);
  });

  it('caches the cooldown on non-ok HTTP answers so a missing or failing endpoint is not polled repeatedly', async () => {
    const EVERY = 6 * 3600_000;
    let clock = 1000;
    let stored = null;
    let calls = 0;
    let reply = () => json(404, { error: 'not published' });
    const check = () => checkNewer({
      issuer: API,
      site: SITE,
      version: '1.5.6',
      every: EVERY,
      now: () => clock,
      fetch: async () => { calls += 1; return reply(); },
      read: async () => stored,
      write: async (entry) => { stored = entry; },
    });

    assert.equal(await check(), null);
    assert.equal(calls, 1);
    assert.deepEqual(stored, { issuer: API, at: 1000, latest: null });

    // Within the 6-hour cooldown, no second request goes out.
    clock += 60_000;
    assert.equal(await check(), null);
    assert.equal(calls, 1, '404 caches cooldown for six hours');

    // Once the cooldown expires, a published update is picked up.
    clock += EVERY;
    reply = () => json(200, { version: '1.5.7', url: `${APP}/app/-/extension/download` });
    assert.deepEqual(await check(), { version: '1.5.7', link: `${APP}/app/-/extension/download` });
    assert.equal(calls, 2);

    // A later 500 after cooldown keeps the last known answer and engages cooldown again.
    clock += EVERY;
    reply = () => json(500, { error: 'boom' });
    assert.deepEqual(await check(), { version: '1.5.7', link: `${APP}/app/-/extension/download` });
    assert.equal(calls, 3);
    clock += 60_000;
    assert.deepEqual(await check(), { version: '1.5.7', link: `${APP}/app/-/extension/download` });
    assert.equal(calls, 3, '500 also engages six-hour cooldown');

    // An explicit 200 { version: null } clears a stale update notice and engages cooldown.
    clock += EVERY;
    reply = () => json(200, { version: null });
    assert.equal(await check(), null);
    assert.equal(calls, 4);
    assert.deepEqual(stored, { issuer: API, at: clock, latest: { version: null } });

    // Network failure (no HTTP response) does not lock out retries for six hours.
    clock += EVERY;
    reply = () => { throw new TypeError('offline'); };
    assert.equal(await check(), null);
    assert.equal(calls, 5);
    clock += 60_000;
    reply = () => json(200, { version: '1.5.8', url: `${APP}/app/-/extension/download` });
    assert.deepEqual(await check(), { version: '1.5.8', link: `${APP}/app/-/extension/download` });
    assert.equal(calls, 6);
  });
});

// The account worker on a stubbed Chrome: who it answers.
describe('account worker', () => {
  const listeners = [];
  /** The tabs the worker opened, and the side panels. */
  const opened = [];
  const panels = [];
  /** What the toolbar icon was pointed at, in order; and whether Chrome offers the side panel, in order. */
  const toolbar = [];
  const offered = [];
  const session = {};
  const local = {};
  const area = (kept) => ({ async get(key) { return { [key]: kept[key] }; }, async set(values) { Object.assign(kept, values); }, async remove(key) { delete kept[key]; } });
  const none = { addListener() {} };
  /** The alarms kept, and the worker's alarm listeners. No `notifications`: the worker raises none. */
  const alarms = new Map();
  const heard = { alarm: [] };
  globalThis.chrome = {
    alarms: { onAlarm: { addListener: (listener) => heard.alarm.push(listener) }, async get(name) { return alarms.get(name); }, async create(name, info) { alarms.set(name, info); }, async clear(name) { alarms.delete(name); } },
    runtime: {
      id: 'ext', getURL: (file) => `chrome-extension://ext/${file}`, getManifest: () => ({ action: { default_popup: 'popup/popup.html' } }), onMessage: { addListener: (listener) => listeners.push(listener) }, onConnect: none,
      async sendMessage() {},
    },
    storage: { local: area(local), session: area(session), sync: { async get(defaults) { return defaults; } } },
    tabs: { onCreated: none, onUpdated: none, onRemoved: none, onReplaced: none, async create(tab) { opened.push(tab); }, async get(id) { return { id, index: 0, windowId: 1, url: id === 9 ? 'chrome://settings/' : 'https://news.example.com/' }; } },
    debugger: { onEvent: none, onDetach: none },
    webNavigation: { onCommitted: none },
    action: { async setBadgeText() {}, async setBadgeBackgroundColor() {}, async setTitle() {}, async setPopup({ popup }) { toolbar.push({ popup }); } },
    sidePanel: { async open(where) { panels.push(where); }, async setPanelBehavior({ openPanelOnActionClick }) { toolbar.push({ openPanelOnActionClick }); }, async setOptions(options) { offered.push(options); } },
    identity: { getRedirectURL: (path) => `https://ext.chromiumapp.org/${path}`, async launchWebAuthFlow() { return ''; } },
  };
  // A signed-out worker cold start must make zero network requests (MV3 wakes workers on every tab/navigation event).
  const startupFetches = [];
  globalThis.fetch = async (url) => { startupFetches.push(String(url)); return json(404, {}); };
  const loaded = import('../extension/account/worker.js').then(() => settle()).then(() => settle());
  const ask = (message, sender) => new Promise((resolve) => { for (const listener of listeners) listener(message, sender, resolve); });

  it('makes zero network calls when a signed-out worker starts', async () => {
    await loaded;
    assert.deepEqual(startupFetches, [], 'signed-out worker cold start must never hit /me or metadata');
  });

  const fromPanel = { id: 'ext', url: 'chrome-extension://ext/walks/panel/panel.html' };
  // The popup and the side panel may ask; a page or another extension may not.
  for (const [label, sender, asks] of [
    ['a page', { id: 'ext', url: 'https://example.com/', tab: { id: 1 } }, ['status', 'sign-in', 'get-pro', 'create', 'remove', 'walk']],
    ['another extension', { id: 'other', url: 'chrome-extension://other/popup/popup.html' }, ['status', 'sign-in', 'get-pro', 'create', 'remove', 'walk']],
  ]) {
    it(`refuses ${label}`, async () => {
      await loaded;
      for (const account of asks) assert.deepEqual(await ask({ account, description: 'A night-shift nurse.', slug: 'ada', tabId: 7 }, sender), { ok: false, why: 'sender' });
      assert.equal(panels.length, 0, 'no side panel opens for anyone but the popup');
    });
  }

  it('tells the popup sign-in is off when the server answers 404, and nothing else', async () => {
    await loaded;
    globalThis.fetch = async () => json(404, {});
    for (const sender of [{ id: 'ext', url: 'chrome-extension://ext/popup/popup.html' }, fromPanel]) {
      const answer = await ask({ account: 'status' }, sender);
      assert.equal(answer.ok, true);
      assert.equal(answer.available, false);
      assert.equal(answer.undecided, undefined, 'a 404 is the server saying no');
    }
  });

  // Catches a cold server read as sign-in off for good: after a reload the first status came before the server
  // answered, and the panel kept Scan alone, with no Sign in with Pro.
  it('tells the panel sign-in is not known yet when the server is not heard, and on offer once it answers', async () => {
    await loaded;
    globalThis.fetch = async () => { throw new TypeError('network'); };
    const cold = await ask({ account: 'status' }, fromPanel);
    assert.deepEqual([cold.ok, cold.available, cold.undecided], [true, false, true]);
    const meta = `${ISSUER}/.well-known/oauth-authorization-server`;
    globalThis.fetch = async (url) => (String(url).endsWith('/me?probe=1') ? json(401, {}) : String(url) === meta ? json(200, META) : json(404, {}));
    const warm = await ask({ account: 'status' }, fromPanel);
    assert.deepEqual([warm.available, warm.undecided], [true, undefined], 'the failed read was not kept');
  });

  const fromPopup = { id: 'ext', url: 'chrome-extension://ext/popup/popup.html' };
  // "Walk this tab", against a stand-in account server that speaks the start door, signed in on a stand-in disk.
  const records = new Map([[ISSUER, kept(ISSUER, 'refresh-walk')]]);
  globalThis.indexedDB = fakeIndexedDB(records);
  const HANDOFF = { v: 1, outing: 'o9', socket: 'wss://impeccable.reviews/api/outings/o9/socket', ticket: 'ticket-0123456789', persona: { name: 'Ines', role: '' }, errand: { name: '', goal: 'Read the top story.', doneWhen: [] }, url: 'https://news.example.com/', allow: [] };
  const posted = [];
  const cancelled = [];
  const made = [];
  const startServer = (walks, mine = () => json(404, {})) => {
    globalThis.fetch = async (url, init = {}) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-walk', refresh_token: 'refresh-walk-2', expires_in: 900 });
      if (url.endsWith('/cancel') && url.startsWith(`${ISSUER}/extension/v1/walks/`)) { cancelled.push([url.slice(ISSUER.length), init.method]); return json(204, null); }
      if (url === `${ISSUER}/extension/v1/walks?can=hears`) { posted.push({ body: JSON.parse(init.body), auth: init.headers.authorization, method: init.method }); return walks(); }
      if (url === `${ISSUER}/extension/v1/personas?can=hears` && !init.method) return json(200, { personas: [{ ...PERSONA, role: 1 }] });
      if (url.startsWith(`${ISSUER}/extension/v1/personas`) && init.method) { made.push({ url, method: init.method, body: init.body ? JSON.parse(init.body) : null }); return mine(); }
      return json(404, {});
    };
  };
  it('checks in on the alarm with no notification, and leaves a journey Chrome can’t ask about to its page', async () => {
    await loaded;
    // One with no site of its own to ask about, and one whose page isn't ours.
    const journeys = [
      { id: 'o7', page: 'https://app.impeccable.style/app/acme/outings/o7', persona: 'Dana', site: 'shop.example.com', task: 'Buy a mug.', at: '2026-11-14T10:00:00Z' },
      { id: 'o8', page: 'https://evil.example.com/app/acme/outings/o8', persona: 'Eve', site: 'evil.example.com', task: 'Sign up.', url: 'https://evil.example.com/', at: '2026-11-14T10:00:00Z' },
    ];
    const asked = [];
    globalThis.fetch = async (url, init = {}) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-in', refresh_token: 'refresh-walk', expires_in: 900 });
      if (url.startsWith(`${ISSUER}/extension/v1/me`)) return json(init.headers?.authorization ? 200 : 401, { email: 'mira@example.com', pro: true });
      if (url.startsWith(`${ISSUER}/extension/v1/waiting`)) { asked.push([url.slice(ISSUER.length), init.method ?? 'GET', init.headers.authorization]); return init.method ? json(204, null) : json(200, { journeys }); }
      return json(404, {});
    };
    const tabsBefore = opened.length;
    // Signed in with Pro: the alarm is kept, every half minute.
    await ask({ account: 'status' }, fromPopup);
    assert.deepEqual(alarms.get('check-in'), { periodInMinutes: 0.5 });
    const tick = () => Promise.all(heard.alarm.map((listener) => listener({ name: 'check-in' }))).then(settle);
    await tick();
    await tick();
    const GET = ['/extension/v1/waiting?auto=1&grants=1&q=1', 'GET', 'Bearer access-in'];
    // Nothing raised, opened or called off: Start on its page (or the server's own wait) is theirs.
    assert.deepEqual(asked, [GET, GET]);
    assert.equal(opened.length, tabsBefore, 'no page opened');
  });

  // Before any walk (a walk under way keeps the icon on its panel too). Chrome offers no side panel to an account without Pro.
  it('reads History for the side panel: the server’s rows, and never one whose link is off our app, counting the dropped once', async () => {
    await loaded;
    const warned = [];
    const { warn } = console;
    console.warn = (...args) => warned.push(args);
    const row = (id, url, ending, repo) => ({ id, task: 'Buy a mug.', persona: { name: 'Dana' }, at: 1, outcome: 'issues', issues: 2, url, ending, repo });
    globalThis.fetch = async (url) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-history', refresh_token: 'refresh-walk', expires_in: 900 });
      if (url === `${ISSUER}/extension/v1/journeys`) return json(200, { ok: true, journeys: [row('o7', 'https://app.impeccable.style/app/acme/outings/o7', { outcome: 'said-no', words: 'You said No' }, 'acme/web'), row('o8', 'https://evil.example.com/app/acme/outings/o8'), row('o9', 'https://app.impeccable.style/app/acme/outings/o9', { outcome: 'some-day' }, 'acme/web\u202e')] });
      // The end screen's re-read: its one journey, by id; one whose review didn't finish says so.
      if (url === `${ISSUER}/extension/v1/journeys?id=o7`) return json(200, { ok: true, journeys: [{ ...row('o7', 'https://app.impeccable.style/app/acme/outings/o7'), reviewIncomplete: true }] });
      return json(404, {});
    };
    const answer = await ask({ account: 'journeys' }, fromPanel);
    await ask({ account: 'journeys' }, fromPanel);
    const one = await ask({ account: 'journeys', id: 'o7' }, fromPanel);
    console.warn = warn;
    assert.deepEqual(one.journeys.map((j) => [j.id, j.reviewIncomplete]), [['o7', true]]);
    // How each ended, from the server's one list when it sends a value from it; an older server's, or one it doesn't know, is none.
    // Its repository as the terminal's list names it; one that isn't an owner/name is none.
    assert.deepEqual([answer.ok, answer.journeys.map((j) => [j.id, j.outcome, j.ending, j.issues, j.repo, j.url])], [true, [['o7', 'issues', 'said-no', 2, 'acme/web', 'https://app.impeccable.style/app/acme/outings/o7'], ['o9', 'issues', null, 2, null, 'https://app.impeccable.style/app/acme/outings/o9']]]);
    // Said once however often asked: the list and the count, never the row's id or link.
    assert.deepEqual([warned.length, warned[0]?.slice(1), /o8|evil/.test(JSON.stringify(warned))], [1, ['journeys', 1], false]);
  });
  // The side panel is the whole extension in Chrome (the decider, 18 Nov): the icon opens it signed in or out, with Pro
  // or without, during a walk and after, and nothing points it at a popup.
  it('opens the side panel from the toolbar icon whatever the account, never a popup', async () => {
    await loaded;
    startServer(() => json(404, {}));
    await ask({ account: 'status' }, fromPopup);
    const served = globalThis.fetch;
    for (const said of [{ pro: false }, {}]) {
      globalThis.fetch = async (url, init = {}) => (url.startsWith(`${ISSUER}/extension/v1/me`) ? json(init.headers?.authorization ? 200 : 401, { email: 'mira@example.com', ...said }) : served(url, init));
      assert.equal((await ask({ account: 'status' }, fromPopup)).pro, false, JSON.stringify(said));
    }
    // REN-2886 item 11: a comped person's plan in the server's words, one plain line; anything else is left out.
    for (const [planLine, shown] of [['Pro, on us until 16 May 2027', 'Pro, on us until 16 May 2027'], ['x'.repeat(121), undefined], ['Pro\non us', undefined]]) {
      globalThis.fetch = async (url, init = {}) => (url.startsWith(`${ISSUER}/extension/v1/me`) ? json(init.headers?.authorization ? 200 : 401, { email: 'mira@example.com', planLine }) : served(url, init));
      assert.equal((await ask({ account: 'status' }, fromPopup)).planLine, shown);
    }
    const { dispatch } = await import('../extension/walks/store.js');
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    dispatch({ type: 'stop' });
    globalThis.fetch = served;
    await ask({ account: 'status' }, fromPopup);
    await ask({ account: 'sign-out' }, fromPopup);
    assert.deepEqual(toolbar.filter((step) => 'popup' in step), []);
    assert.deepEqual(
      [toolbar.filter((step) => 'openPanelOnActionClick' in step).map((step) => step.openPanelOnActionClick), offered.filter((option) => !('tabId' in option))],
      [[false], [{ enabled: false }]],
    );
    records.set(ISSUER, kept(ISSUER, 'refresh-walk'));
  });

  const start = (tabId = 7) => ask({ account: 'walk', persona: { preset: 'ines' }, task: ' Read the top story. ', tabId }, fromPopup);

  for (const [label, walks, answer, cancels = false] of [
    ['hands the server’s block and the tab to the walk, and nothing of the sign-in', () => json(201, { handoff: HANDOFF }), { ok: true, panel: true }],
    ['says walks are not there yet when the door answers 404', () => json(404, {}), { ok: false, why: 'unavailable' }],
    ['asks to sign in again for a grant made before walks', () => json(403, { error: 'insufficient_scope' }), { ok: false, why: 'scope' }],
    ['says the account has no Pro when the server refuses it', () => json(403, { error: 'not-pro' }), { ok: false, why: 'not-pro' }],
    ['says too many when the server caps the person’s journeys', () => json(429, { error: 'too-many' }), { ok: false, why: 'too-many' }],
    // Catches 3 Dec: a workspace the start refuses read as “Couldn’t do that. Try again.”, with no reason.
    ['names a refusal the server names', () => json(403, { error: 'not-team' }), { ok: false, why: 'not-team' }],
    ['names a refusal the server names, on a 404 too', () => json(404, { error: 'not-enabled' }), { ok: false, why: 'not-enabled' }],
    // Refused after the server made the outing: called off at once, so it does not block the next start for two minutes.
    ['hands nothing over for a socket off the server’s pair, and calls the outing off', () => json(201, { handoff: { ...HANDOFF, socket: 'wss://example.com/api/outings/o9/socket' } }), { ok: false, why: 'failed' }, true],
    ['hands nothing over for a block of another site than the tab’s, and calls the outing off', () => json(201, { handoff: { ...HANDOFF, url: 'https://other.example.com/' } }), { ok: false, why: 'failed' }, true],
  ]) {
    it(`walks the person’s tab: ${label}`, async () => {
      await loaded;
      startServer(walks);
      delete session.handoff;
      (await import('../extension/walks/store.js')).dispatch({ type: 'stop' });
      const before = cancelled.length;
      assert.deepEqual(await start(), answer);
      await settle();
      assert.deepEqual(cancelled.slice(before), cancels ? [['/extension/v1/walks/o9/cancel', 'POST']] : []);
      assert.deepEqual(posted.at(-1), { body: { persona: { preset: 'ines' }, task: 'Read the top story.', url: 'https://news.example.com/' }, auth: 'Bearer access-walk', method: 'POST' });
      assert.deepEqual(offered.at(-1), { tabId: 7, path: 'walks/panel/panel.html?tab=7', enabled: true });
      assert.deepEqual(panels.at(-1), { tabId: 7 });
      assert.deepEqual(session.handoff ? [session.handoff.outing, session.handoff.adopt] : null, answer.ok ? ['o9', 7] : null);
      assert.equal(JSON.stringify(session.handoff ?? {}).includes('access-walk') || JSON.stringify(session.handoff ?? {}).includes('refresh-walk'), false, 'no token ever reaches the walk');
    });
  }

  it('starts no walk on a tab that is not a web page', async () => {
    await loaded;
    startServer(() => json(201, { handoff: HANDOFF }));
    const sent = posted.length;
    assert.deepEqual(await start(9), { ok: false, why: 'tab' });
    assert.equal(posted.length, sent, 'the server is not asked');
  });

  // The hand-off would be refused: an outing made then would wait two minutes for nothing, and block the next start.
  it('starts no walk while another is under way: the server is not asked', async () => {
    await loaded;
    startServer(() => json(201, { handoff: HANDOFF }));
    const { dispatch } = await import('../extension/walks/store.js');
    dispatch({ type: 'stop' });
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:3000' } });
    const sent = posted.length;
    assert.deepEqual(await start(), { ok: false, why: 'failed' });
    assert.equal(posted.length, sent);
    dispatch({ type: 'stop' });
  });

  // Catches a second journey allowed where it was started being called off while Chrome walks the first: its start is
  // asked for only once no walk is under way, and a waiting journey's own question in the side panel is no walk.
  it('asks the server to start a journey allowed where it was started only while no walk is under way', async () => {
    await loaded;
    const { dispatch } = await import('../extension/walks/store.js');
    const { askJourney, withdrawJourney } = await import('../extension/walks/control.js');
    const row = { id: 'o5', page: 'https://app.impeccable.style/app/acme/outings/o5', persona: 'Dana', site: 'localhost:3000', task: 'Buy a mug.', url: 'http://localhost:3000/', grant: { allow: 'once', origin: 'http://localhost:3000' } };
    const posts = [];
    globalThis.fetch = async (url, init = {}) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-in', refresh_token: 'refresh-walk', expires_in: 900 });
      if (url.startsWith(`${ISSUER}/extension/v1/me`)) return json(init.headers?.authorization ? 200 : 401, { email: 'mira@example.com', pro: true });
      if (url.startsWith(`${ISSUER}/extension/v1/waiting/`)) { posts.push(url.slice(ISSUER.length)); return json(409, { error: 'not-waiting' }); }
      if (url.startsWith(`${ISSUER}/extension/v1/waiting`)) return json(200, { journeys: [row] });
      return json(404, {});
    };
    await ask({ account: 'status' }, fromPopup);
    const tick = () => Promise.all(heard.alarm.map((listener) => listener({ name: 'check-in' }))).then(settle);
    dispatch({ type: 'stop' });
    dispatch({ type: 'handoff', handoff: { persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, site: 'http://localhost:4000' } });
    await tick();
    await tick();
    assert.deepEqual(posts, [], 'neither started nor called off while another walks');
    dispatch({ type: 'stop' });
    dispatch({ type: 'agent-over' });
    const question = askJourney('http://localhost:3000', 'Your agent');
    await settle();
    await tick();
    withdrawJourney();
    await question;
    assert.deepEqual(posts, ['/extension/v1/waiting/o5/start']);
  });

  for (const [label, persona] of [['one of the person’s own personas as `mine`, never `own`', { mine: 'night-nurse' }], ['a default persona, which has no app', { own: 'default:robert' }]]) {
    it(`starts a walk with ${label}`, async () => {
      await loaded;
      startServer(() => json(201, { handoff: HANDOFF }));
      (await import('../extension/walks/store.js')).dispatch({ type: 'stop' });
      const sent = posted.length;
      await ask({ account: 'walk', persona, task: 'Read the top story.', tabId: 7 }, fromPopup);
      assert.deepEqual(posted.slice(sent).map((p) => p.body.persona), [persona]);
    });
  }

  // The width picked goes to the server only where its /me says it takes one (`widths`); the walk runs at it either way.
  // Likewise an app persona's app beside its slug (`ownApp`), as slugs repeat across apps.
  const TIDY = { workspace: 'acme', repo: 'tidy', app: 'web' };
  for (const [label, widths, device] of [['a server that takes widths and apps', true, 'mobile'], ['an older server, which refuses a key it does not know', false, undefined]]) {
    it(`starts a walk at Phone width, telling ${label} ${device ? 'the device and the app' : 'nothing of them'}`, async () => {
      await loaded;
      startServer(() => json(201, { handoff: HANDOFF }));
      const served = globalThis.fetch;
      globalThis.fetch = async (url, init = {}) => (url === `${ISSUER}/extension/v1/me` ? json(200, { email: 'mira@example.com', pro: true, ...(widths ? { widths, ownApp: true } : {}) }) : served(url, init));
      delete session.handoff;
      // The walks before this one are still waiting for their tab: ended, so this one may start.
      (await import('../extension/walks/store.js')).dispatch({ type: 'stop' });
      assert.deepEqual(await ask({ account: 'walk', persona: { own: 'mira', app: TIDY }, task: 'Read the top story.', tabId: 7, device: 'phone', sees: 'older' }, fromPopup), { ok: true, panel: true });
      assert.deepEqual([posted.at(-1).body.device, posted.at(-1).body.persona], [device, widths ? { own: 'mira', app: TIDY } : { own: 'mira' }]);
      // How the persona sees goes with this journey alone (sight.js), and never to the server.
      assert.deepEqual([session.handoff.device, session.handoff.sees, 'sees' in posted.at(-1).body], ['phone', 'older', false]);
    });
  }

  // When /me can't be read, the last answer this server gave on widths stands; with none ever, the walk runs at Desktop and its plan says so.
  for (const [label, kept, width] of [['its last answer, kept', true, 'phone'], ['no answer ever', undefined, 'desktop']]) {
    it(`plans and starts a Phone walk when the server can't be asked about widths: ${label}`, async () => {
      await loaded;
      startServer(() => json(201, { handoff: HANDOFF }));
      const served = globalThis.fetch;
      globalThis.fetch = async (url, init = {}) => {
        if (url === `${ISSUER}/extension/v1/me`) return json(503, {});
        if (url === `${ISSUER}/extension/v1/walks/plan?can=hears`) return json(200, { plan: { id: 'plan_0123456789abcdef', steps: [{ text: 'Read it', risky: false }] } });
        return served(url, init);
      };
      await chrome.storage.local.remove(`widths:${ISSUER}`);
      if (kept !== undefined) await chrome.storage.local.set({ [`widths:${ISSUER}`]: kept });
      const planned = await ask({ account: 'plan', persona: { preset: 'ines' }, task: 'Read the top story.', tabId: 7, device: 'phone' }, fromPopup);
      assert.equal(planned.width, width, JSON.stringify(planned));
      delete session.handoff;
      (await import('../extension/walks/store.js')).dispatch({ type: 'stop' });
      assert.equal((await ask({ account: 'walk', persona: { preset: 'ines' }, task: 'Read the top story.', tabId: 7, device: 'phone' }, fromPopup)).ok, true);
      assert.deepEqual([posted.at(-1).body.device, session.handoff.device], width === 'phone' ? ['mobile', 'phone'] : [undefined, undefined]);
    });
  }

  // Catches a plan the side panel asks as the person pauses writing going out unmarked, so the server can't count the
  // ones never sent; and a sent one marked as early (REN-2190).
  it('marks a plan asked before the task was sent as early, and only that one', async () => {
    await loaded;
    const served = globalThis.fetch;
    const asked = [];
    globalThis.fetch = async (url, init = {}) => {
      if (String(url).startsWith(`${ISSUER}/extension/v1/walks/plan`)) { asked.push(String(url)); return json(200, { plan: { id: 'plan_0123456789abcdef', steps: [{ text: 'Read it', risky: false }] } }); }
      return served(url, init);
    };
    try {
      for (const early of [true, false]) assert.equal((await ask({ account: 'plan', persona: { preset: 'ines' }, task: 'Read the top story.', tabId: 7, ...(early ? { early } : {}) }, fromPanel)).ok, true);
      assert.deepEqual(asked, [`${ISSUER}/extension/v1/walks/plan?can=hears&early=1`, `${ISSUER}/extension/v1/walks/plan?can=hears`]);
    } finally {
      globalThis.fetch = served;
    }
  });

  // Catches the side panel losing what a step that can't be undone does: it could then show only a mark.
  it('keeps what a risky plan step does, and only a kind it knows', async () => {
    await loaded;
    const served = globalThis.fetch;
    const steps = [{ text: 'Pay for it', risky: true, kind: 'pay' }, { text: 'Delete it', risky: true, kind: 'drop-tables' }, { text: 'Look', risky: false }];
    globalThis.fetch = async (url, init = {}) => (String(url).startsWith(`${ISSUER}/extension/v1/walks/plan`) ? json(200, { plan: { id: 'plan_0123456789abcdef', risky: true, steps } }) : served(url, init));
    try {
      const planned = await ask({ account: 'plan', persona: { preset: 'ines' }, task: 'Buy the cheapest one.', tabId: 7 }, fromPanel);
      assert.deepEqual(planned.plan.steps.map((s) => s.kind), ['pay', undefined, undefined], JSON.stringify(planned));
    } finally {
      globalThis.fetch = served;
    }
  });

  // Making a persona: each answer the server gives, as the popup (or the side panel's empty home) hears it.
  const PERSONA = { name: 'Rosa', role: 'A night-shift nurse', slug: 'rosa', mine: true };
  const create = (description, sender = fromPopup) => ask({ account: 'create', description }, sender);
  for (const [status, body, answer, sender] of [
    [201, { persona: PERSONA }, { ok: true, persona: PERSONA }, fromPanel],
    [200, { persona: PERSONA }, { ok: true, persona: PERSONA }],
    [400, { error: 'invalid', field: 'description' }, { ok: false, why: 'short' }],
    [403, { error: 'insufficient_scope' }, { ok: false, why: 'scope' }],
    [404, {}, { ok: false, why: 'unavailable' }],
    [409, { error: 'limit', max: 3 }, { ok: false, why: 'limit', max: 3 }],
    [429, { error: 'quota', retryAt: 0 }, { ok: false, why: 'quota' }],
    [502, { error: 'draft' }, { ok: false, why: 'failed' }],
  ]) {
    it(`creates a persona: a ${status} is ${answer.ok ? 'the persona' : answer.why}`, async () => {
      await loaded;
      startServer(() => json(404, {}), () => json(status, body));
      session.personaCreate = null;
      assert.deepEqual(await create(`  A night-shift nurse, answer ${status}.  `, sender), answer);
      assert.deepEqual(Object.keys(made.at(-1).body), ['description', 'requestId']);
      assert.equal(made.at(-1).body.description, `A night-shift nurse, answer ${status}.`);
    });
  }

  it('sends a retry of the same description with the same request id, and a new one after it was made', async () => {
    await loaded;
    const answers = [json(502, { error: 'draft' }), json(201, { persona: PERSONA }), json(201, { persona: PERSONA })];
    startServer(() => json(404, {}), () => answers.shift());
    session.personaCreate = null;
    const before = made.length;
    assert.equal((await create('A night-shift nurse.')).ok, false);
    assert.equal((await create('A night-shift nurse.')).ok, true);
    await create('A night-shift nurse.');
    const ids = made.slice(before).map((m) => m.body.requestId);
    assert.match(ids[0], /^[A-Za-z0-9_-]{8,64}$/);
    assert.deepEqual([ids[1] === ids[0], ids[2] === ids[0]], [true, false]);
  });

  // The device and disability picked go to the server only where its /me says it takes them (`ownTraits`): an older
  // one refuses a key it does not know, so the persona is made from the words alone.
  for (const [label, ownTraits, sent] of [['a server that takes them', true, { device: 'mobile', disability: 'low-vision' }], ['an older server', undefined, {}]]) {
    it(`creates a persona on Phone with low vision, telling ${label} ${ownTraits ? 'both' : 'neither'}`, async () => {
      await loaded;
      startServer(() => json(404, {}), () => json(201, { persona: PERSONA }));
      const served = globalThis.fetch;
      globalThis.fetch = async (url, init = {}) => (url === `${ISSUER}/extension/v1/me` ? json(200, { email: 'mira@example.com', pro: true, widths: true, ownApp: true, ...(ownTraits ? { ownTraits } : {}) }) : served(url, init));
      session.personaCreate = null;
      const before = made.length;
      await create('A night-shift nurse.');
      assert.equal((await ask({ account: 'create', description: 'A night-shift nurse.', device: 'phone', disability: 'low-vision' }, fromPopup)).ok, true);
      const [plain, picked] = made.slice(before).map((m) => m.body);
      // The same words with a device and disability picked are another persona: a new id.
      const { requestId, description, ...traits } = picked;
      assert.deepEqual([requestId === plain.requestId, description, traits], [false, 'A night-shift nurse.', sent]);
    });
  }

  it('tells the next popup of a persona sent and never answered (the worker ended), and resends it with its request id', async () => {
    await loaded;
    startServer(() => json(404, {}), () => json(201, { persona: PERSONA }));
    session.personaCreate = { description: 'A night-shift nurse.', requestId: 'kept-0123456789', open: true };
    assert.deepEqual(await ask({ account: 'personas' }, fromPopup), { ok: true, personas: [{ ...PERSONA, role: '' }], creating: 'A night-shift nurse.' });
    await create('A night-shift nurse.');
    assert.equal(made.at(-1).body.requestId, 'kept-0123456789');
  });

  // The side panel's home asks for the personas itself, and is told whether signing in again would help.
  for (const [label, personas, token, answer, asked = {}, path = '/extension/v1/personas?can=hears'] of [
    ['lists them', () => json(200, { personas: [PERSONA] }), () => json(200, {}), { ok: true, personas: [PERSONA] }],
    // One of the six everyone has: its `default:` slug, and how it sees, kept for the walk.
    ['lists a default persona', () => json(200, { personas: [{ name: 'Robert', role: '', profile: 'Retired.', slug: 'default:robert', default: true, sees: 'older-eyes' }] }), () => json(200, {}),
      { ok: true, personas: [{ name: 'Robert', role: '', slug: 'default:robert', default: true, sees: 'older-eyes', about: 'Retired.' }] }],
    // A card on a phone or tablet: its screen, kept for the panel's Screen.
    ['lists a default persona on her phone', () => json(200, { personas: [{ name: 'Maya', role: '', slug: 'default:maya', default: true, situation: { device: 'mobile', minutes: 3 } }] }), () => json(200, {}),
      { ok: true, personas: [{ name: 'Maya', role: '', slug: 'default:maya', default: true, device: 'mobile' }] }],
    // The tab's origin alone, never its path: the server answers the personas of the app at that host, or the defaults.
    ['for the tab’s address', () => json(200, { personas: [PERSONA], defaults: true, reason: 'no-app-here' }), () => json(200, {}), { ok: true, personas: [PERSONA] },
      { url: 'https://tidy.example/todos/7?q=milk' }, '/extension/v1/personas?url=https%3A%2F%2Ftidy.example&can=hears'],
    ['for one app', () => json(200, { personas: [PERSONA] }), () => json(200, {}), { ok: true, personas: [PERSONA] },
      { app: { workspace: 'acme', repo: 'tidy', app: 'web' } }, '/extension/v1/personas?workspace=acme&repo=tidy&app=web&can=hears'],
    ['says try again when the server fails', () => json(500, {}), () => json(200, {}), { ok: false, why: 'personas' }],
    ['says sign in again when the server ended the sign-in', () => json(401, {}), () => json(400, { error: 'invalid_grant' }), { ok: false, why: 'signed-out' }],
  ]) {
    it(`answers the side panel’s personas: ${label}`, async () => {
      await loaded;
      session.personaCreate = null;
      globalThis.fetch = async (url) => {
        if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
        if (url === META.token_endpoint) return token();
        return url === `${ISSUER}${path}` ? personas() : json(404, {});
      };
      assert.deepEqual(await ask({ account: 'personas', ...asked }, fromPanel), answer);
      records.set(ISSUER, kept(ISSUER, 'refresh-walk'));
    });
  }

  // The server's face link answers only with the bearer, so the panel gets the picture itself; a link off the door never sees the token.
  it('hands the side panel each listed face as a picture fetched with the bearer, and sends no token off the door', async () => {
    await loaded;
    session.personaCreate = null;
    const door = `${ISSUER}/extension/v1/faces?link=a.b`, away = 'https://elsewhere.example/extension/v1/faces?link=a.b';
    const asked = [];
    globalThis.fetch = async (url, init = {}) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-face', refresh_token: 'refresh-walk', expires_in: 900 });
      if (url === `${ISSUER}/extension/v1/personas?can=hears`) return json(200, { personas: ['Maya', 'Sam', 'Grace'].map((name, i) => ({ name, role: '', slug: `default:${name.toLowerCase()}`, default: true, face: { src: [door, away, `${door}x`][i], crop: { x: 0.17, y: 0.2, zoom: 3.6 } } })) });
      asked.push(url);
      return url === door && init.headers?.authorization?.startsWith('Bearer ') ? new Response(new Uint8Array([1, 2, 3]), { headers: { 'content-type': 'image/jpeg' } }) : new Response(null, { status: 404 });
    };
    const answer = await ask({ account: 'personas' }, fromPanel);
    assert.deepEqual(answer.personas.map((p) => p.face ?? null), ['data:image/jpeg;base64,AQID', null, null]);
    assert.equal(asked.includes(away), false);
    records.set(ISSUER, kept(ISSUER, 'refresh-walk'));
  });

  // The panel waiting for a new persona's photo, or a default's the server is still drawing, asks again every few
  // seconds: only the faces still missing, not every one.
  it('fetches only the faces the side panel says are still missing, the person’s own or a default', async () => {
    await loaded;
    session.personaCreate = null;
    const asked = [];
    globalThis.fetch = async (url) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-face', refresh_token: 'refresh-walk', expires_in: 900 });
      if (url === `${ISSUER}/extension/v1/personas?can=hears`) {
        return json(200, { personas: [['Nora', 'nora', true], ['Ada', 'ada', true], ['Maya', 'default:maya', false]].map(([name, slug, mine]) => ({ name, role: '', slug, ...(mine ? { mine } : { default: true }), face: { src: `${ISSUER}/extension/v1/faces?link=${name}`, crop: { x: 0, y: 0, zoom: 1 } } })) });
      }
      asked.push(url);
      return new Response(new Uint8Array([1, 2, 3]), { headers: { 'content-type': 'image/jpeg' } });
    };
    const answer = await ask({ account: 'personas', faceless: ['nora', 'default:maya'] }, fromPanel);
    assert.deepEqual([asked.sort(), answer.personas.map((p) => Boolean(p.face))], [[`${ISSUER}/extension/v1/faces?link=Maya`, `${ISSUER}/extension/v1/faces?link=Nora`], [true, false, true]]);
    records.set(ISSUER, kept(ISSUER, 'refresh-walk'));
  });

  it('sends nothing for a description under eight characters', async () => {
    await loaded;
    startServer(() => json(404, {}), () => json(201, { persona: PERSONA }));
    const before = made.length;
    assert.deepEqual(await create(' Nurse '), { ok: false, why: 'short' });
    assert.equal(made.length, before);
  });

  // From the popup or the side panel's Your personas.
  for (const [status, ok, sender] of [[204, true, fromPopup], [404, true, fromPopup], [500, false, fromPopup], [204, true, fromPanel]]) {
    it(`removes one of the person’s own personas: a ${status} is ${ok ? 'done' : 'not'}${sender === fromPanel ? ', asked from the side panel' : ''}`, async () => {
      await loaded;
      startServer(() => json(404, {}), () => json(status, null));
      assert.deepEqual(await ask({ account: 'remove', slug: 'rosa' }, sender), { ok });
      assert.deepEqual(made.at(-1), { url: `${ISSUER}/extension/v1/personas/mine/rosa`, method: 'DELETE', body: null });
    });
  }

  // Abdul's copy (8 Dec): a store package loaded unpacked drops the manifest key, so its id is its own and no server lets
  // it in. Its failed sign-in says so, rather than "try again"; a copy of ours says the real reason.
  it('says a failed sign-in is this copy of the extension, when its id is none of ours', async () => {
    await loaded;
    startServer(() => json(404, {}));
    const { id } = chrome.runtime;
    const warn = console.warn;
    console.warn = () => undefined;
    chrome.identity.launchWebAuthFlow = async () => { throw new Error('closed'); };
    try {
      assert.deepEqual(await ask({ account: 'sign-in' }, fromPanel), { ok: false, why: 'copy' });
      chrome.runtime.id = 'apffhogljdpdafpcjokfkgbcmhldjmpi';
      assert.deepEqual(await ask({ account: 'sign-in' }, { ...fromPanel, id: chrome.runtime.id }), { ok: false, why: 'cancelled' });
    } finally {
      chrome.runtime.id = id;
      console.warn = warn;
    }
  });

  // A sign-in from the extension opens the Pro welcome page; that page's button (welcome.js) opens the side panel on its tab.
  it('opens the Pro welcome page on the server’s app host after the first sign-in only, and the side panel when that page alone asks', async () => {
    await loaded;
    startServer(() => json(404, {}));
    chrome.identity.launchWebAuthFlow = async ({ url }) => `${REDIRECT}?${new URLSearchParams({ code: 'code-0123456789', state: new URL(url).searchParams.get('state'), iss: ISSUER })}`;
    const tabs = opened.length;
    for (let n = 0; n < 2; n += 1) assert.equal((await ask({ account: 'sign-in' }, fromPanel)).signedIn, true);
    assert.deepEqual([opened.slice(tabs).map((tab) => tab.url), session.connected], [['https://app.impeccable.style/pro/welcome'], true], 'and the side panel says it is connected');
    const page = { id: 'ext', frameId: 0, url: 'https://app.impeccable.style/pro/welcome', tab: { id: 12, windowId: 3 } };
    const legacy = { ...page, url: 'https://impeccable.reviews/pro/welcome', tab: { id: 13, windowId: 3 } };
    const before = panels.length;
    for (const sender of [{ ...page, url: 'https://app.impeccable.style/pricing' }, { ...page, url: 'https://app.impeccable-staging.style/pro/welcome' }, { ...page, url: 'https://evil.example/pro/welcome' }, { ...page, id: 'other' }, page, legacy]) {
      for (const listener of listeners) listener({ panel: 'open' }, sender, () => undefined);
    }
    assert.deepEqual(offered.at(-2), { tabId: 12, path: 'walks/panel/panel.html?tab=12', enabled: true });
    assert.deepEqual(offered.at(-1), { tabId: 13, path: 'walks/panel/panel.html?tab=13', enabled: true });
    assert.deepEqual(panels.slice(before), [{ tabId: 12 }, { tabId: 13 }]);
  });

  it('opens the Pro welcome page once when an account signed in without Pro gets it', async () => {
    await loaded;
    delete local.welcomeSeen;
    let pro = false;
    globalThis.fetch = async (url, init = {}) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-pro', refresh_token: 'refresh-walk', expires_in: 900 });
      if (url.startsWith(`${ISSUER}/extension/v1/me`)) return json(init.headers?.authorization ? 200 : 401, { email: 'mira@example.com', pro });
      return json(404, {});
    };
    const tabs = opened.length;
    assert.equal((await ask({ account: 'status' }, fromPanel)).pro, false);
    pro = true;
    for (let n = 0; n < 2; n += 1) assert.equal((await ask({ account: 'status' }, fromPanel)).pro, true);
    await settle();
    assert.deepEqual(opened.slice(tabs).map((tab) => tab.url), ['https://app.impeccable.style/pro/welcome']);
  });

  // Greptile on #2014: an inconclusive /me (5xx) while the reviewer stays signed in must keep noApp so the panel
  // doesn't restore clickable app links; signing out or switching to a non-reviewer account clears it.
  it('keeps the reviewer’s noApp through a failed /me and clears it on sign-out or a non-reviewer account', async () => {
    await loaded;
    let me = () => json(200, { email: 'Chrome Web Store reviewer', pro: true, reviewer: true });
    globalThis.fetch = async (url, init = {}) => {
      if (url === `${ISSUER}/.well-known/oauth-authorization-server`) return json(200, META);
      if (url === META.token_endpoint) return json(200, { token_type: 'Bearer', access_token: 'access-rev', refresh_token: 'refresh-walk', expires_in: 900 });
      if (url.startsWith(`${ISSUER}/extension/v1/me`)) return init.headers?.authorization ? me() : json(401, {});
      return json(404, {});
    };
    const confirmed = await ask({ account: 'status' }, fromPanel);
    assert.deepEqual([confirmed.signedIn, confirmed.noApp], [true, true]);
    // Temporary 5xx on /me while still signed in: noApp stands.
    me = () => json(503, {});
    const flaky = await ask({ account: 'status' }, fromPanel);
    assert.deepEqual([flaky.signedIn, flaky.noApp], [true, true]);
    // Signing out clears it, so a later sign-in whose first /me fails never inherits the reviewer's noApp.
    const out = await ask({ account: 'sign-out' }, fromPanel);
    assert.deepEqual([out.signedIn, out.noApp], [false, undefined]);
    chrome.identity.launchWebAuthFlow = async ({ url }) => `${REDIRECT}?${new URLSearchParams({ code: 'code-0123456789', state: new URL(url).searchParams.get('state'), iss: ISSUER })}`;
    const afterSignIn = await ask({ account: 'sign-in' }, fromPanel);
    assert.deepEqual([afterSignIn.signedIn, afterSignIn.noApp], [true, undefined]);
    // A confirmed reviewer read followed by signing in over the kept grant clears noApp even if the new /me fails.
    me = () => json(200, { email: 'Chrome Web Store reviewer', pro: true, reviewer: true });
    assert.equal((await ask({ account: 'status' }, fromPanel)).noApp, true);
    me = () => json(503, {});
    const overKept = await ask({ account: 'sign-in' }, fromPanel);
    assert.deepEqual([overKept.signedIn, overKept.noApp], [true, undefined]);
    // A confirmed reviewer read followed by a non-reviewer read clears noApp too.
    me = () => json(200, { email: 'Chrome Web Store reviewer', pro: true, reviewer: true });
    assert.equal((await ask({ account: 'status' }, fromPanel)).noApp, true);
    me = () => json(200, { email: 'mira@example.com', pro: true });
    assert.equal((await ask({ account: 'status' }, fromPanel)).noApp, undefined);
    me = () => json(503, {});
    assert.equal((await ask({ account: 'status' }, fromPanel)).noApp, undefined);
    records.set(ISSUER, kept(ISSUER, 'refresh-walk'));
  });
});

// The welcome page's script (manifest.json), on a stub page: the mark the page reads, and its button.
describe('agent check-in', () => {
  // A worker Chrome ended and started again: the same session storage and alarms, a new check-in. No `notifications`
  // in this Chrome: the check-in needs none.
  it('never takes a journey twice across a worker started again, and takes a server its own journeys alone', async () => {
    const { checkIns } = await import('../extension/account/waiting.js');
    const kept = {};
    const made = [];
    const starts = [];
    const alarms = new Map();
    const chrome = {
      storage: { session: { async get(key) { return { [key]: kept[key] }; }, async set(values) { Object.assign(kept, values); }, async remove(key) { delete kept[key]; } } },
      alarms: { async get(name) { return alarms.get(name); }, async create(name, info) { made.push(name); alarms.set(name, info); }, async clear(name) { alarms.delete(name); } },
    };
    // A server lists a journey until it has started; each server its own.
    const startedOn = new Set();
    const session = { async waiting() { return startedOn.has(server) ? [] : [{ id: 'o7', page: 'https://app.impeccable.style/app/acme/outings/o7', persona: 'Dana', site: 'shop.example.com', task: 'Buy a mug.', url: 'https://shop.example.com/' }]; } };
    const auto = { sites: async () => ['https://shop.example.com'], start: async (journey) => { starts.push(journey.id); startedOn.add(server); return { ok: true }; }, withdraw() {} };
    let server = 'https://api.impeccable.style';
    const worker = () => checkIns({ session, chrome, issuer: () => server, auto });
    for (let start = 0; start < 2; start++) {
      const again = worker();
      await again.keep(true);
      await Promise.all([again.checkIn(), again.checkIn({ start: true })]);
    }
    assert.deepEqual(starts, ['o7']);
    assert.deepEqual(made, ['check-in']);
    // Another server, then signed out: each starts from nothing.
    server = 'http://api.localhost:8787';
    await worker().checkIn();
    await worker().forget();
    startedOn.clear();
    await worker().checkIn();
    assert.deepEqual(starts, ['o7', 'o7', 'o7']);
    // The server out of reach leaves the alarm; signed out or no Pro drops it.
    await worker().keep(null);
    assert.equal(alarms.size, 1);
    await worker().keep(false);
    assert.equal(alarms.size, 0);
  });

  // Catches server A's journeys started, kept as B's and called off to B after a switch mid-check-in.
  for (const [label, after] of [['the person switches server', 'http://api.localhost:8787'], ['the person signs out', null]]) {
    it(`starts and keeps nothing from a check-in still under way when ${label}`, async () => {
      const { checkIns } = await import('../extension/account/waiting.js');
      const kept = {};
      const starts = [];
      const declined = [];
      const chrome = {
        storage: { session: { async get(key) { return { [key]: kept[key] }; }, async set(values) { Object.assign(kept, values); }, async remove(key) { delete kept[key]; } } },
      };
      let answer;
      const session = {
        waiting: () => new Promise((resolve) => { answer = resolve; }),
        async decline(id) { declined.push(id); return { ok: true }; },
      };
      let server = 'https://api.impeccable.style';
      const auto = { sites: async () => ['https://shop.example.com'], start: async (journey) => { starts.push(journey.id); return { ok: true }; }, withdraw() {} };
      const agent = checkIns({ session, chrome, issuer: () => server, auto });
      const checking = agent.checkIn();
      await new Promise((resolve) => setImmediate(resolve));
      await agent.forget();
      if (after) server = after;
      answer([{ id: 'o7', page: 'https://app.impeccable.style/app/acme/outings/o7', persona: 'Dana', site: 'shop.example.com', task: 'Buy a mug.', url: 'https://shop.example.com/' }]);
      await checking;
      assert.deepEqual([starts, declined, kept.agentJourneys], [[], [], undefined]);
    });
  }
});

describe('welcome page', () => {
  it('marks the page as having the extension, and its open-panel button asks the worker instead of following its link', () => {
    const root = { dataset: {} };
    let click;
    const sent = [];
    const document = { documentElement: root, addEventListener: (type, listener) => { if (type === 'click') click = listener; } };
    vm.runInNewContext(readFileSync(new URL('../extension/account/welcome.js', import.meta.url), 'utf8'), { document, chrome: { runtime: { async sendMessage(message) { sent.push(message); } } } });
    assert.equal(root.dataset.impeccableExtension, 'ready');
    const press = (marked) => {
      const event = { prevented: false, preventDefault() { this.prevented = true; }, target: { closest: (selector) => (marked && selector === '[data-impeccable-open-panel]' ? {} : null) } };
      click(event);
      return event.prevented;
    };
    assert.deepEqual([press(false), press(true), JSON.parse(JSON.stringify(sent))], [false, true, [{ panel: 'open' }]]);
  });
});

// REN-3189: a journey the person's own agent asked for starts on its own on a site they always allow, and asks once elsewhere.
describe('agent journeys that start on their own', async () => {
  const { checkIns } = await import('../extension/account/waiting.js');
  const ID = '01a25300-0000-7000-8000-000000000001';
  const journey = (url) => ({ id: ID, page: `https://app.impeccable.style/app/acme/outings/${ID}`, persona: 'Maya', site: new URL(url).host, task: 'Book a table', url });
  function harness({ url = 'http://localhost:3000/book', sites = [], auto = true, start = { ok: true }, issuer = () => 'https://api.impeccable.style', allowing = async () => {} } = {}) {
    const tabs = [];
    const starts = [];
    // The site each start allowed for itself alone (a once grant), or null.
    const onces = [];
    const asks = [];
    const declines = [];
    // The side panel's site question: each one asked, answered by the test.
    const panel = [];
    // `busy`: Chrome walks another journey.
    const h = { withdrawn: 0, busy: false };
    const kept = {};
    const allowed = [...sites];
    const listed = [journey(url)];
    // No `notifications`: nothing here raises one.
    const chrome = {
      storage: { session: { get: async (key) => ({ [key]: kept[key] }), set: async (values) => { Object.assign(kept, values); }, remove: async (key) => { delete kept[key]; } } },
      runtime: { getURL: (file) => file },
      tabs: { create: async (opts) => { tabs.push(opts); } },
    };
    const waitedWith = [];
    const session = {
      waiting: async (how) => { waitedWith.push(how); return listed; },
      decline: async (id) => { declines.push(id); return { ok: true }; },
      askWaiting: async (id, host) => { asks.push([id, host]); return { ok: true }; },
    };
    const agent = checkIns({
      session, chrome, issuer,
      auto: auto ? {
        busy: async () => h.busy, sites: async () => allowed, allow: async (origin) => { allowed.push(origin); await allowing(); }, start: async (j, still, once) => { starts.push([j.id, typeof still]); onces.push(once ?? null); return start; },
        ask: (origin, left) => new Promise((answer) => { panel.push({ origin, answer, ...(left ? { left } : {}) }); }), withdraw: () => { h.withdrawn += 1; for (const asked of panel) asked.answer('void'); },
      } : null,
    });
    return Object.assign(h, { agent, tabs, starts, onces, asks, declines, allowed, waitedWith, panel, listed });
  }
  const turns = async () => { for (let turn = 0; turn < 20; turn++) await new Promise((resolve) => setImmediate(resolve)); };

  it('starts one unasked on a site they always allow, and tells the server this build can', async () => {
    const h = harness({ sites: ['http://localhost:3000'] });
    await h.agent.checkIn();
    assert.deepEqual([h.starts, h.panel.length, h.waitedWith[0]], [[[ID, 'function']], 0, { auto: true }]);
  });

  // A journey with no grant, on a site not always allowed yet: the side panel asks, once, and the server is told so.
  it('asks in the side panel on a site not allowed yet: Always allow there allows the site and starts it with no page, and the next one there starts unasked', async () => {
    const h = harness();
    await h.agent.checkIn();
    assert.deepEqual([h.panel.map((p) => p.origin), h.asks, h.starts], [['http://localhost:3000'], [[ID, 'localhost:3000']], []]);
    h.panel[0].answer('always');
    await turns();
    assert.deepEqual([h.allowed, h.starts, h.tabs], [['http://localhost:3000'], [[ID, 'function']], []]);
    const NEXT = '01a25300-0000-7000-8000-000000000002';
    h.listed.splice(0, 1, { ...journey('http://localhost:3000/menu'), id: NEXT });
    await h.agent.checkIn();
    assert.deepEqual([h.starts.map(([id]) => id), h.panel.length], [[ID, NEXT], 1]);
  });

  // Catches the side panel's question about a waiting journey showing no time left when the server sent one.
  it('asks about a waiting journey’s site with the time Chrome has left to begin it', async () => {
    const h = harness();
    h.listed.splice(0, 1, { ...h.listed[0], left: 120_000 });
    await h.agent.checkIn();
    assert.deepEqual(h.panel.map((p) => p.left), [120_000]);
  });

  // Allowed since it was shown (Always allow on the agent's own question, say): it starts at the next check-in.
  it('starts a waiting journey once its site is allowed since it was shown, and never one the person said Not now to', async () => {
    const h = harness();
    await h.agent.checkIn();
    h.allowed.push('http://localhost:3000');
    await h.agent.checkIn();
    await h.agent.checkIn();
    assert.deepEqual(h.starts, [[ID, 'function']]);
    const declined = harness();
    await declined.agent.checkIn();
    declined.panel[0].answer('no');
    await turns();
    declined.allowed.push('http://localhost:3000');
    await declined.agent.checkIn();
    assert.deepEqual(declined.starts, []);
  });

  // Nothing in the side panel could answer for it: left to Start on its page, never called off or asked about here.
  for (const [label, arrange] of [
    ['no site of its own', (h) => { delete h.listed[0].url; }],
    ['our own app as its site', (h) => { h.listed[0].url = 'https://app.impeccable.style/app/acme'; }],
    ['a page that is not one of our outing pages', (h) => { h.listed[0].page = 'https://evil.example.com/app/acme/outings/x'; }],
  ]) {
    it(`leaves a journey the side panel can't ask about to its page (${label})`, async () => {
      const h = harness();
      arrange(h);
      await h.agent.checkIn();
      await h.agent.checkIn();
      assert.deepEqual([h.declines, h.panel.length, h.starts, h.tabs], [[], 0, [], []]);
    });
  }

  for (const [answer, outcome] of [
    ['once', { tabs: [journey('http://localhost:3000/').page], declines: [], askedAgain: false }],
    ['no', { tabs: [], declines: [ID], askedAgain: false }],
    ['timeout', { tabs: [], declines: [], askedAgain: true }],
  ]) {
    it(`answers the side panel's ${answer} for a waiting journey, and allows no site`, async () => {
      const h = harness();
      await h.agent.checkIn();
      h.panel[0].answer(answer);
      await turns();
      await h.agent.checkIn();
      assert.deepEqual({ tabs: h.tabs.map((t) => t.url), declines: h.declines, askedAgain: h.panel.length === 2 }, outcome);
      assert.deepEqual([h.allowed, h.starts], [[], []]);
    });
  }

  // A sign-out or a server switch while the side panel's Always allow is still allowing the site: the journey doesn't start.
  for (const [label, during] of [['a sign-out', (h) => h.agent.forget()], ['a switch of server', (h, set) => set('https://api.example-other.style')]]) {
    it(`starts nothing when ${label} comes while Always allow is allowing the site`, async () => {
      let server = 'https://api.impeccable.style';
      let go;
      const h = harness({ issuer: () => server, allowing: () => new Promise((resolve) => { go = resolve; }) });
      await h.agent.checkIn();
      h.panel[0].answer('always');
      for (let turn = 0; turn < 20 && !go; turn++) await new Promise((resolve) => setImmediate(resolve));
      await during(h, (next) => { server = next; });
      go();
      await turns();
      assert.deepEqual(h.starts, []);
    });
  }

  // A check-in an alarm starts while a sign-out is still under way starts nothing (cross-model read).
  it('starts nothing from a check-in while a sign-out is still under way', async () => {
    const h = harness({ sites: ['http://localhost:3000'] });
    let finish;
    const forgetting = h.agent.forget(new Promise((done) => { finish = done; }));
    await forgetting;
    await h.agent.checkIn();
    assert.deepEqual([h.starts, h.panel.length], [[], 0]);
    finish();
    await new Promise((resolve) => setImmediate(resolve));
    await h.agent.checkIn();
    assert.equal(h.starts.length, 1, 'once it has finished, check-ins go on');
  });

  it('calls off a journey it was handed but couldn’t walk, until the server hears', async () => {
    const h = harness({ sites: ['http://localhost:3000'], start: { ok: false, why: 'refused' } });
    await h.agent.checkIn();
    assert.deepEqual([h.declines, h.panel.length], [[ID], 0]);
  });

  it('tries once more at the next check-in one it couldn’t start, asking nothing, and leaves one that is gone', async () => {
    const failed = harness({ sites: ['http://localhost:3000'], start: { ok: false, why: 'failed' } });
    await failed.agent.checkIn();
    await failed.agent.checkIn();
    assert.deepEqual([failed.starts.length, failed.panel.length, failed.declines, failed.asks], [2, 0, [], []]);
    const gone = harness({ sites: ['http://localhost:3000'], start: { ok: false, why: 'gone' } });
    await gone.agent.checkIn();
    assert.deepEqual([gone.panel.length, gone.declines], [0, []]);
  });

  // Remote approvals: allowed where it was started (chat or the terminal), it starts with nothing asked in Chrome.
  const SITE = 'http://localhost:3000';
  for (const [label, grant, start, outcome] of [
    ['always: its site joins the list and it starts', { allow: 'always', origin: SITE }, { ok: true }, { allowed: [SITE], onces: [null], declines: [] }],
    ['once: it starts on that site alone, kept nowhere', { allow: 'once', origin: SITE }, { ok: true }, { allowed: [], onces: [SITE], declines: [] }],
    ['once this browser can’t take it: called off', { allow: 'once', origin: SITE }, { ok: false, why: 'refused' }, { allowed: [], onces: [SITE], declines: [ID] }],
    ['once the server didn’t answer: tried once more at once, then again at the next check-in', { allow: 'once', origin: SITE }, { ok: false, why: 'failed' }, { allowed: [], onces: [SITE, SITE, SITE, SITE], declines: [] }],
  ]) {
    it(`starts a journey allowed where it was started with no question or page (${label})`, async () => {
      const h = harness({ start });
      h.listed.splice(0, 1, { ...journey('http://localhost:3000/book'), grant });
      await h.agent.checkIn();
      await h.agent.checkIn();
      assert.deepEqual({ allowed: h.allowed, onces: h.onces, declines: h.declines }, outcome);
      assert.deepEqual([h.panel.length, h.tabs], [0, []]);
    });
  }

  // On a site they always allow, while Chrome walks another journey, a journey waits its turn and is never handed over to
  // be refused and called off. It starts once Chrome is free; one whose wait ran out meanwhile (no longer listed) never
  // does. However the site came to be always allowed, and allowed where it was started too (Greptile on #2170).
  const FIRST = '01a25300-0000-7000-8000-000000000009';
  for (const [label, arrange] of [
    ['always allowed in Chrome', async (h) => { h.allowed.push(SITE); h.busy = true; await h.agent.checkIn(); }],
    ['allowed where it was started too', async (h) => { h.allowed.push(SITE); h.listed[0].grant = { allow: 'once', origin: SITE }; h.busy = true; await h.agent.checkIn(); }],
    ['the first of two that came together walks', async (h) => { h.allowed.push(SITE); h.listed.unshift({ ...journey(`${SITE}/menu`), id: FIRST }); await h.agent.checkIn(); h.listed.shift(); h.busy = true; }],
    ['Always allow in the side panel', async (h) => { await h.agent.checkIn(); h.busy = true; h.panel[0].answer('always'); await turns(); }],
    ['allowed since it was shown', async (h) => { await h.agent.checkIn(); h.allowed.push(SITE); h.busy = true; }],
  ]) {
    it(`keeps a journey on an always-allowed site waiting while Chrome is busy, and starts it once Chrome is free (${label})`, async () => {
      for (const ranOut of [false, true]) {
        const h = harness();
        const started = () => h.starts.filter(([id]) => id === ID).length;
        await arrange(h);
        await h.agent.checkIn();
        assert.deepEqual([started(), h.declines], [0, []]);
        if (ranOut) h.listed.splice(0);
        h.busy = false;
        await h.agent.checkIn();
        assert.deepEqual([started(), h.declines], [ranOut ? 0 : 1, []]);
      }
    });
  }

  // Four waiting, the fourth allowed where it was started: it starts, and the three before it wait for the side panel.
  it('starts a granted journey listed after three with no grant, and leaves those three to the side panel', async () => {
    const h = harness();
    const one = (n, grant) => ({ ...journey(`http://localhost:3000/${n}`), id: `01a25300-0000-7000-8000-00000000001${n}`, ...(grant ? { grant } : {}) });
    h.listed.splice(0, 1, one(1), one(2), one(3), one(4, { allow: 'once', origin: SITE }));
    await h.agent.checkIn();
    assert.deepEqual([h.asks.map(([id]) => id), h.starts.map(([id]) => id), h.onces, h.declines], [[1, 2, 3].map((n) => one(n).id), [one(4).id], [SITE], []]);
  });

  it('acts on no grant for another site or for our own app: the side panel asks about the one, the other is left to its page', async () => {
    for (const [url, origin, asked, declines] of [['http://localhost:3000/book', 'http://localhost:4000', 1, []], ['https://app.impeccable.style/app/acme', 'https://app.impeccable.style', 0, []]]) {
      const h = harness({ url });
      h.listed[0].grant = { allow: 'always', origin };
      await h.agent.checkIn();
      assert.deepEqual([h.allowed, h.starts, h.panel.length, h.declines], [[], [], asked, declines]);
    }
  });

  it('starts one asked about in the side panel once it is allowed where it was started: the question goes', async () => {
    const h = harness();
    await h.agent.checkIn();
    assert.equal(h.panel.length, 1);
    h.listed[0] = { ...h.listed[0], grant: { allow: 'once', origin: SITE } };
    await h.agent.checkIn();
    await h.agent.checkIn();
    assert.deepEqual([h.onces, h.allowed, h.withdrawn], [[SITE], [], 1]);
    await turns();
    assert.deepEqual([h.starts.length, h.allowed], [1, []]);
  });

  it('takes away the side panel’s question about a journey no longer listed (answered or stopped where it was started)', async () => {
    const h = harness();
    await h.agent.checkIn();
    h.listed.splice(0);
    await h.agent.checkIn();
    await h.agent.checkIn();
    assert.deepEqual([h.withdrawn, h.starts], [1, []]);
  });

  // A Yes/No standing in Chrome, answered where the journey was started: only an answer given to that question (`q`)
  // counts, for a walk started from its page (which the terminal opens) as for one the agent started.
  const ASK = { kind: 'send', what: 'Submit "Continue"', q: 'q-question-b' };
  const given = (value, ask = ASK) => ({ ok: true, answer: { ask: ask.kind, question: ask.what, value, ...(ask.q ? { q: ask.q } : {}) } });
  const PAGE_START = { outing: ID, socket: 'wss://impeccable.reviews/api/outings/x/socket', tabId: 4 };
  for (const [label, handoff, replies, opened, outcome, ask = ASK] of [
    ['its answer, past nothing yet, a failed read and a late one to another question in the same words', PAGE_START, [{ ok: true, answer: null }, { ok: false }, given('yes', { ...ASK, q: 'q-question-a' }), given('yes', { kind: ASK.kind, what: ASK.what }), given('no')], Infinity, { said: 'no', asked: 5 }],
    ['its answer for a journey the agent started', { ...PAGE_START, authorized: ['http://localhost:3000'] }, [given('yes')], Infinity, { said: 'yes', asked: 1 }],
    ['nothing for a question with no q, whatever answer is given', PAGE_START, [given('yes', { kind: ASK.kind, what: ASK.what })], Infinity, { said: null, asked: 0 }, { kind: ASK.kind, what: ASK.what }],
    ['nothing once the server has no such journey', PAGE_START, [{ ok: false, gone: true }, given('yes')], Infinity, { said: null, asked: 1 }],
    ['nothing once the question closed in Chrome', PAGE_START, [{ ok: true, answer: null }, given('yes')], 1, { said: null, asked: 1 }],
    ['nothing for a walk that is no journey', undefined, [given('yes')], Infinity, { said: null, asked: 0 }],
  ]) {
    it(`takes from where a journey was started ${label}`, async () => {
      const { answersFor, ANSWER_EVERY_MS } = await import('../extension/account/waiting.js');
      const waits = [];
      let asked = 0;
      const session = { answer: async (id) => { assert.equal(id, ID); asked += 1; return replies.shift(); } };
      const chrome = { storage: { session: { get: async (key) => ({ [key]: handoff }) } } };
      const said = await answersFor({ session, chrome, issuer: () => 'https://api.impeccable.style', wait: async (ms) => { waits.push(ms); } })(ask, () => asked < opened);
      assert.deepEqual({ said, asked }, outcome);
      assert.ok(waits.every((ms) => ms === ANSWER_EVERY_MS));
    });
  }

  // Continue after a sign-in, said where the journey was started: the first word not taken yet, asked only while the walk
  // stays paused there.
  const carried = (at) => ({ ok: true, answer: null, ...(at ? { carryOn: { origin: 'https://accounts.example.com', at } } : {}) });
  for (const [label, handoff, replies, opened, seen, outcome] of [
    ['a word not taken yet, past none, a failed read and the one taken before', PAGE_START, [carried(null), { ok: false }, carried('t1'), carried('t2')], Infinity, 't1', { at: 't2', asked: 4 }],
    ['nothing once the server has no such journey', PAGE_START, [{ ok: false, gone: true }, carried('t2')], Infinity, null, { at: null, asked: 1 }],
    ['nothing once the walk went on in Chrome', PAGE_START, [carried(null), carried('t2')], 1, null, { at: null, asked: 1 }],
    ['nothing for a walk that is no journey', undefined, [carried('t2')], Infinity, null, { at: null, asked: 0 }],
  ]) {
    it(`takes a continue from where a journey was started: ${label}`, async () => {
      const { continuesFor, ANSWER_EVERY_MS } = await import('../extension/account/waiting.js');
      let asked = 0;
      const session = { answer: async (id) => { assert.equal(id, ID); asked += 1; return replies.shift(); } };
      const chrome = { storage: { session: { get: async (key) => ({ [key]: handoff }) } } };
      const waits = [];
      const at = await continuesFor({ session, chrome, issuer: () => 'https://api.impeccable.style', wait: async (ms) => { waits.push(ms); } })(() => asked < opened, seen);
      assert.deepEqual({ at, asked }, outcome);
      assert.ok(waits.every((ms) => ms === ANSWER_EVERY_MS));
    });
  }

  // Catches the time left the server says while a question or a sign-in stands never reaching the side panel.
  it('passes on the time left the server says while it polls for an answer or a continue', async () => {
    const { answersFor, continuesFor } = await import('../extension/account/waiting.js');
    const replies = [{ ok: true, answer: null, left: 200_000 }, { ok: true, answer: null }, given('yes'), { ok: true, answer: null, left: 400_000 }, carried('t2')];
    const session = { answer: async () => replies.shift() };
    const chrome = { storage: { session: { get: async (key) => ({ [key]: PAGE_START }) } } };
    const heard = [];
    const at = { session, chrome, issuer: () => 'https://api.impeccable.style', wait: async () => {} };
    const said = await answersFor(at)(ASK, () => true, (ms) => heard.push(ms));
    const carriedOn = await continuesFor(at)(() => true, null, (ms) => heard.push(ms));
    assert.deepEqual([said, carriedOn, heard], ['yes', 't2', [200_000, 400_000]]);
  });

  it('checks in not at all in a build that can neither start nor ask about one', async () => {
    const h = harness({ auto: false, sites: ['http://localhost:3000'] });
    await h.agent.checkIn();
    assert.deepEqual([h.starts, h.waitedWith, h.declines], [[], [], []]);
  });
});
