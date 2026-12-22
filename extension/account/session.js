// The extension's one signed-in session, kept by the background worker alone.
//
//   - The refresh token outlives a browser restart, so it is kept on disk: in this extension's own IndexedDB. No
//     content script can open it (a content script has its page's storage, never the extension's), and no website.
//     Every page of this extension could (the popup, the side panel, the offscreen document): the
//     boundary is this extension's own code, and only this file opens it. chrome.storage.local could be held to the
//     same pages with `setAccessLevel('TRUSTED_CONTEXTS')`, but content scripts can read it until that call has run;
//     IndexedDB needs no such call.
//   - The access token lives in the worker's memory only, and is fetched again when it runs out or the worker starts.
//   - One refresh at a time for each server: the server rotates refresh tokens on every use.
//   - What it is doing is kept on disk as it does it (see STATES), so a worker Chrome ends at any moment starts again
//     from where it was: a new refresh token is on disk before it is used or anyone hears of it.
//   - Signing out is at once, here; the server is asked to end the grant after, and again until it answers.
// Nothing here hands a token to anyone: worker.js answers the popup with facts (signed in, the email), never tokens.
import {
  CLIENT_ID, authorizeUrl, challengeFor, codeBody, metadataUrl, randomText, readCallback, readMetadata, readTokens, refreshBody, resourceFor, revokeBody,
} from './flow.js';
import { isOutingPage } from '../walks/handoff.js';
import { ENDINGS } from '../walks/view.js';

/** The refresh tokens' place on disk: one record per account server, by its exact origin, in this extension's IndexedDB. */
export function idbStore(name = 'impeccable-account') {
  const open = () => new Promise((resolve, reject) => {
    const req = indexedDB.open(name, 1);
    req.onupgradeneeded = () => req.result.createObjectStore('grant');
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  const run = async (mode, act) => {
    const db = await open();
    try {
      return await new Promise((resolve, reject) => {
        const tx = db.transaction('grant', mode);
        const req = act(tx.objectStore('grant'));
        // Done once the transaction commits: a write whose request went through can still be aborted before then.
        tx.oncomplete = () => resolve(req.result);
        tx.onabort = () => reject(tx.error ?? req.error ?? new Error('the account record was not saved'));
        tx.onerror = () => reject(req.error ?? tx.error ?? new Error('the account record was not saved'));
      });
    } finally {
      db.close();
    }
  };
  return {
    get: async (key) => (await run('readonly', (s) => s.get(key))) ?? null,
    set: (key, record) => run('readwrite', (s) => s.put(record, key)),
    clear: (key) => run('readwrite', (s) => s.delete(key)),
  };
}

const form = { 'content-type': 'application/x-www-form-urlencoded', accept: 'application/json' };
/** Every request that carries a token goes where it was sent or nowhere: a redirect is an error, never followed. */
const sealed = { credentials: 'omit', redirect: 'error' };

/**
 * STATES. Each server's record on disk says where its sign-in is, and is written before each step it names is taken:
 *   - `signing-in`: the sign-in window is open for the `pending` sign-in (its `state` only; the verifier stays in
 *     memory). A worker that starts again finds the window gone with the one before it: signed out. A sign-in over a
 *     kept grant (one that adds a scope) stays signed in with `pending` beside it, until the new grant replaces it.
 *   - `signed-in`: `refresh` is the refresh token.
 *   - `refreshing`: `refresh` is being traded. Started again, it is traded again: the server takes a refresh token
 *     just used once more for a while, so a worker ended between the server's answer and the disk keeps its sign-in.
 *   - `signing-out`: signed out here; the server has yet to hear it. Signed out is no record at all.
 * Beside the state, `retire` holds refresh tokens the server is still to be told to end (a sign-out, or tokens that
 * came back after their sign-in was over): asked on each start and each status, until the server answers.
 */
const SIGNED_IN = ['signed-in', 'refreshing'];
/** A persona's name in the person's own list, as the server gives it. */
const SLUG = /^[a-z0-9-]{1,80}$/;
/** A listed persona's slug: an app's or the person's own, or one of the six everyone has (`default:maya`). */
const LISTED = /^(?:[a-z0-9-]{1,80}|default:[a-z]{1,20})$/;
/** An app as the server lists it (`/apps`): its workspace, repository and app, and its name. */
const APP_PART = /^[A-Za-z0-9._-]{1,100}$/;
/** An app's three keys, or null: each must be a string, as a regex's test reads a missing one as "undefined". */
export const appOf = (p) => (['workspace', 'repo', 'app'].every((key) => typeof p?.[key] === 'string' && APP_PART.test(p[key])) ? { workspace: p.workspace, repo: p.repo, app: p.app } : null);
/**
 * A persona as the server lists it, field by field: `{ name, role, slug?, mine?, default?, app?, sees?, about? }`
 * (`mine`: the person's own, by slug; `default`: one of the six; `app`: the app whose cast it is, as slugs repeat across
 * apps; `sees`: how it sees the page). Its face is fetched apart (`faceOf`).
 */
const personaOf = (p) => ({
  name: p.name, role: typeof p.role === 'string' ? p.role : '',
  ...(LISTED.test(p.slug) ? { slug: p.slug, ...(p.mine === true ? { mine: true } : p.default === true ? { default: true } : appOf(p) ? { app: appOf(p) } : {}) } : {}),
  ...(p.sees === 'older-eyes' || p.sees === 'colour-blind' ? { sees: p.sees } : {}),
  ...(p.situation?.device === 'mobile' || p.situation?.device === 'tablet' ? { device: p.situation.device } : {}),
  ...(typeof (p.profile ?? p.about) === 'string' && (p.profile ?? p.about) ? { about: (p.profile ?? p.about).slice(0, 1500) } : {}),
});
/** A face sheet's small copy, as the server's face door answers it: a picture of at most this many bytes. */
const FACE_TYPES = ['image/jpeg', 'image/png', 'image/webp'];
const FACE_BYTES = 256 * 1024;
/** A grant the person gave where a journey was started, as the check-in reads it: `{ allow, origin }` for the start `url`'s own origin, or null. */
const journeyGrant = (grant, url) => {
  if (!grant || (grant.allow !== 'once' && grant.allow !== 'always') || typeof grant.origin !== 'string') return null;
  try { return new URL(url).origin === grant.origin ? { allow: grant.allow, origin: grant.origin } : null; } catch { return null; }
};
/** Whether `value` is a web origin alone (scheme, host and port), as the server names a site. */
const originOnly = (value) => {
  try { const at = new URL(value); return /^https?:$/.test(at.protocol) && at.origin === value; } catch { return false; }
};
/** The most waiting journeys a check-in reads: the oldest three, and journeys allowed where they were started after them. */
const WAITING_MOST = 10;
/** A waiting journey's id: an outing's, as the hand-off takes it (walks/handoff.js `ID`). */
const WAITING_ID = /^[A-Za-z0-9_-]{1,80}$/;
/** A repository as History names it: `owner/name`, as GitHub spells them. */
const REPO = /^[A-Za-z0-9-]{1,39}\/[A-Za-z0-9._-]{1,100}$/;
/** Whether the server's ms until something ends is one to show: a positive count of at most an hour. */
const leftOf = (ms) => Number.isFinite(ms) && ms > 0 && ms <= 3_600_000;
/** How a journey in History ended, as the server says it. */
const OUTCOMES = ['issues', 'done', 'stopped', 'failed', 'running'];
/** A plan's id: a signed string the server reads back, bound to the persona, task and site it was made for. */
export const PLAN_ID = /^[A-Za-z0-9._~+/=-]{1,4096}$/;
/** What a step that can't be undone does, as the server says it: kept only when it is one of these. */
const KINDS = ['delete', 'pay', 'send'];
/** A plan as the server answers it: `{ id, steps: [{ text, risky, kind? }], risky }`, or null. */
function planOf(plan) {
  const steps = Array.isArray(plan?.steps) ? plan.steps.filter((s) => typeof s?.text === 'string' && s.text.trim()).slice(0, 12).map((s) => ({ text: s.text.slice(0, 200), risky: s.risky === true, ...(KINDS.includes(s.kind) ? { kind: s.kind } : {}) })) : [];
  if (typeof plan?.id !== 'string' || !PLAN_ID.test(plan.id) || steps.length === 0) return null;
  return { id: plan.id, steps, risky: plan.risky === true || steps.some((s) => s.risky) };
}
/** Why creating a persona did not happen, by the server's answer. */
const CREATE_WHY = { 404: 'unavailable', 409: 'limit', 429: 'quota' };
/** The server's refusal of a person whose account has no Impeccable Pro: it decides on every request, never this code. */
/** The plan in the server's words for a comped person ("Pro, on us until 16 May 2027"): one plain line, at most 120 characters. */
const planLineOf = (line) => (typeof line === 'string' && line.trim() && line.length <= 120 && !/[\u0000-\u001F\u007F]/.test(line) ? { planLine: line.trim() } : {});
const notPro = (answer) => answer?.status === 403 && answer.json?.error === 'not-pro';
/** The server's refusals of a journey that the panel names in words of its own (walks/panel/copy.js `why`), not as a failure. */
const NAMED_REFUSALS = ['not-team', 'not-enabled', 'no-persona', 'busy', 'not-started', 'bad-url', 'no-repo'];
const namedRefusal = (answer) => (answer && answer.status >= 400 && NAMED_REFUSALS.includes(answer.json?.error) ? answer.json.error : null);
/** How long asking whether sign-in is offered may take, each read and its body: past it, no. */
export const OFFER_DEADLINE_MS = 4000;
const within = (pending) => Promise.race([pending, new Promise((_, no) => { setTimeout(() => no(new Error('the account server is slow')), OFFER_DEADLINE_MS); })]);
/** What the server says it offers in its metadata, each off unless it says so. */
const OFFERS_OFF = { signIn: false, live: false, reviewer: false };
/** A revocation refusal that will never change: the token is as good as ended. */
const RETIRE_FINAL = ['invalid_token', 'unsupported_token_type'];
/** The first wait before asking again to end a token, doubled each time, up to the longest. */
const RETIRE_FIRST_WAIT_MS = 30_000;
const RETIRE_LONGEST_WAIT_MS = 30 * 60_000;
/** How long one positive metadata read (`signIn: true`) answers `available()` and `liveOffered()` after it lands. */
const OFFERS_SHARED_MS = 5 * 60_000;
/** Exponential backoff for unexpected `/me` 401s while still signed in: minutes, never seconds (2m -> 4m -> ... -> 60m). */
export const ME_BACKOFF_FIRST_MS = 2 * 60_000;
export const ME_BACKOFF_MAX_MS = 60 * 60_000;
const RETRY_AFTER_MIN_MS = 60_000;
const RETRY_AFTER_MAX_MS = 60 * 60_000;
/** How long one `/setup` read answers `loopInstalled()` (shorter on error/unknown so transient failures recover). */
const LOOP_CHECK_MS = 10 * 60_000;
const LOOP_CHECK_RETRY_MS = 30_000;

function parseRetryAfterMs(header, nowMs) {
  if (typeof header !== 'string' || !header.trim()) return 0;
  const trimmed = header.trim();
  if (/^\d+$/.test(trimmed)) {
    const ms = Number(trimmed) * 1000;
    return Math.min(Math.max(ms, RETRY_AFTER_MIN_MS), RETRY_AFTER_MAX_MS);
  }
  const at = Date.parse(trimmed);
  if (!Number.isFinite(at)) return 0;
  const ms = at - nowMs;
  return ms > 0 ? Math.min(Math.max(ms, RETRY_AFTER_MIN_MS), RETRY_AFTER_MAX_MS) : 0;
}

/**
 * A session against the server `issuer()` names. `fetch` and `store` are the network and the disk; `launch` opens
 * the sign-in window and resolves to the address it came back on.
 *
 * Every kept sign-in is tied to the server it was made with: its record names that issuer, the resource its tokens
 * are for and this extension's client id, and is kept under that issuer's exact origin. Refreshing and signing out
 * only ever go to the recorded issuer. Each call reads the server in use once, at its start, and works for that server
 * alone; one that finds the server changed under it when an answer comes back hands nothing on.
 */
export function createSession({ fetch, store, issuer, launch, redirectUri, now = () => Date.now(), warn = (...args) => console.warn(...args), backoff = null }) {
  /** The access token, in memory only: `{ token, until, issuer }`. */
  let access = null;
  /** Per-issuer `/me` 401 exponential backoff (`{ streak, until }`), mirrored to `backoff` store when provided. */
  const meBackoffs = new Map();
  const readMeBackoff = async (at) => {
    if (meBackoffs.has(at)) return meBackoffs.get(at);
    const saved = backoff ? await backoff.get(at).catch(() => null) : null;
    if (saved && Number.isFinite(saved.until) && Number.isInteger(saved.streak) && saved.streak > 0) {
      meBackoffs.set(at, saved);
      return saved;
    }
    return null;
  };
  const writeMeBackoff = async (at, entry) => {
    if (entry) meBackoffs.set(at, entry);
    else meBackoffs.delete(at);
    if (backoff) await (entry ? backoff.set(at, entry) : backoff.clear(at)).catch(() => undefined);
  };
  /** Each server's wait before its tokens to end are asked again, after an answer that was not final. */
  const retireWaits = new Map();
  /** The refresh under way for each issuer: a second caller for the same one waits for the first. */
  const refreshing = new Map();
  const doors = new Map();
  /** Each server's record is changed one change at a time, so no change is lost to another. */
  const queues = new Map();

  async function server(at) {
    if (!doors.has(at)) {
      const answer = await fetch(metadataUrl(at), { headers: { accept: 'application/json' }, credentials: 'omit', redirect: 'error' });
      const read = answer.ok ? readMetadata(await answer.json().catch(() => null), at) : null;
      if (!read) throw new Error('the account server did not describe itself');
      doors.set(at, read);
    }
    return doors.get(at);
  }

  /** `at`'s record, if it is whole and its own. */
  const record = async (at) => {
    const kept = await store.get(at);
    return kept?.issuer === at && kept.client === CLIENT_ID && kept.resource === resourceFor(at) ? { retire: [], ...kept } : null;
  };

  /** Changes `at`'s record: `change` gets it (or null) and answers the next one, or null for none. Resolves to it. */
  function edit(at, change) {
    const done = (queues.get(at) ?? Promise.resolve()).then(async () => {
      let next = change(await record(at));
      // Signed out with something still to end is signing out; with nothing, no record at all.
      if (next && ['signed-out', 'signing-out'].includes(next.state)) next = next.retire.length ? { state: 'signing-out', retire: next.retire } : null;
      if (next) {
        const kept = { ...next, issuer: at, resource: resourceFor(at), client: CLIENT_ID };
        await store.set(at, kept);
        return kept;
      }
      await store.clear(at);
      return null;
    });
    queues.set(at, done.catch(() => undefined));
    return done;
  }
  /** The record moved to `state`, keeping what it must still tell the server; `extra` fields beside it. */
  const to = (state, extra = {}) => (was) => ({ state, retire: was?.retire ?? [], ...extra });

  /** The grant kept for `at`, if signed in. */
  const grantOf = async (at) => {
    const kept = await record(at);
    return kept && SIGNED_IN.includes(kept.state) && typeof kept.refresh === 'string' ? kept : null;
  };

  /** Sends `body` to `at`'s token door: `{ tokens }`, or `{ refused }` when the server ended the grant. */
  async function trade(at, body) {
    const { token } = await server(at);
    const answer = await fetch(token, { method: 'POST', headers: form, body, ...sealed });
    const json = await answer.json().catch(() => null);
    if (!answer.ok) return { refused: json?.error === 'invalid_grant' };
    const tokens = readTokens(json);
    return tokens ? { tokens } : { refused: false };
  }

  /**
   * Keeps the tokens a trade for `at` came back with, if the sign-in they are for (`expected`, the state it was in)
   * is still the one on disk; else they are only kept to be ended. The new refresh token is on disk before anyone
   * uses the access token.
   */
  async function keep(at, expected, tokens, ours = (was) => was?.state === expected) {
    let current = false;
    let replaced = [];
    await edit(at, (was) => {
      current = ours(was);
      // What the grant holds, as the token server said it; a refresh that says nothing keeps what it held.
      const scope = tokens.scope ?? (expected === 'refreshing' ? was?.scope : undefined);
      // A sign-in over a kept grant replaces it, and the server is told to end the old one. A refresh keeps a sign-in
      // still waiting beside it.
      replaced = current && expected === 'signing-in' && SIGNED_IN.includes(was.state) && was.refresh ? [was.refresh] : [];
      const waiting = expected === 'refreshing' && was?.pending ? { pending: was.pending } : {};
      return current ? { state: 'signed-in', retire: [...was.retire, ...replaced], refresh: tokens.refresh, ...(typeof scope === 'string' ? { scope } : {}), ...waiting } : { ...(was ?? { state: 'signed-out' }), retire: [...(was?.retire ?? []), tokens.refresh] };
    });
    if (!current) { void retire(at); return false; }
    if (replaced.length) void retire(at);
    if (expected === 'signing-in') {
      accountGen++;
      if (loopStatus?.at === at) loopStatus = null;
      void writeMeBackoff(at, null);
    }
    access = { token: tokens.access, until: now() + tokens.expiresIn * 1000 - 30_000, issuer: at };
    return true;
  }

  /** Fresh tokens for `at` from its kept refresh token. One at a time for each server. */
  function refresh(at) {
    if (!refreshing.has(at)) {
      refreshing.set(at, (async () => {
        try {
          const grant = await grantOf(at);
          if (!grant) return null;
          await edit(at, (was) => (was?.refresh === grant.refresh && SIGNED_IN.includes(was.state) ? { ...was, state: 'refreshing' } : was));
          const traded = await trade(at, refreshBody({ refresh: grant.refresh, issuer: at }));
          // The grant ended (revoked, expired, or a refresh token used too often): signed out.
          if (traded.refused) {
            accountGen++;
            if (loopStatus?.at === at) loopStatus = null;
            void writeMeBackoff(at, null);
            await edit(at, (was) => (was?.refresh === grant.refresh ? to('signed-out')(was) : was));
          }
          if (!traded.tokens) return null;
          return (await keep(at, 'refreshing', traded.tokens)) ? traded.tokens.access : null;
        } finally {
          refreshing.delete(at);
        }
      })());
    }
    return refreshing.get(at);
  }

  async function token(at) {
    if (access && access.issuer === at && access.until > now()) return access.token;
    return refresh(at);
  }

  /**
   * A request to `at`'s extension door with its access token (a GET, `body` posted as JSON, or `method`): once more
   * after a refresh if the server says it is stale. Resolves to the server's Response (its 401 when even the fresh token
   * was refused), or null when nothing could be sent. `signal` cancels it, body and all; `extra` adds headers, the same
   * on the retry.
   */
  async function send(at, path, body, method = body ? 'POST' : undefined, signal = undefined, extra = {}) {
    for (let tries = 0; tries < 2; tries++) {
      const bearer = tries === 0 ? await token(at) : await refresh(at);
      // No token, cancelled while waiting, or server changed: nothing is sent anywhere.
      if (!bearer || issuer() !== at || signal?.aborted) return null;
      const headers = { ...extra, authorization: `Bearer ${bearer}`, accept: 'application/json', ...(body ? { 'content-type': 'application/json' } : {}) };
      const answer = await fetch(`${resourceFor(at)}${path}`, { headers, ...(method ? { method } : {}), ...(body ? { body: JSON.stringify(body) } : {}), ...(signal ? { signal } : {}), ...sealed });
      if (answer.status === 401 && tries === 0) { if (access?.token === bearer) access = null; continue; }
      if (answer.status === 401 && access?.token === bearer) access = null;
      return answer;
    }
  }
  /** `send`, read whole: `{ status, json }`, or null when nothing could be sent. */
  async function call(at, path, body, method) {
    const answer = await send(at, path, body, method);
    return answer && { status: answer.status, json: await answer.json().catch(() => null) };
  }
  const read = async (at, path) => { const answer = await call(at, path); return answer && answer.status >= 200 && answer.status < 300 ? answer.json : null; };

  /** The lists whose dropped rows were said: once each for this worker, as the check-in reads `waiting` every half minute. */
  const warned = new Set();
  /**
   * `list[key]`'s rows that `keep` reads, or null when there is no list. Rows it can't read (the server's answer moved
   * on from this build) are counted and said once: the list's `name` and the count, never an id or a link.
   */
  function rowsOf(list, key, keep, name = key) {
    const all = Array.isArray(list?.[key]) ? list[key] : null;
    const rows = all?.filter(keep) ?? null;
    if (rows && rows.length < all.length && !warned.has(name)) { warned.add(name); warn('account rows dropped', name, all.length - rows.length); }
    return rows;
  }

  /**
   * A listed persona's face (`face: { src, crop }`) as a `data:` address the panel can paint: `src` is a short-lived
   * link on `at`'s own face door that answers only with the bearer, so a CSS `url()` could never load it. A link
   * anywhere else is never sent the token. Anything that goes wrong: null, and the panel shows the initial.
   */
  async function faceOf(at, face) {
    const src = face?.src;
    if (typeof src !== 'string' || src.length > 4096 || !src.startsWith(`${resourceFor(at)}/faces?link=`)) return null;
    try {
      const bearer = await token(at);
      if (!bearer || issuer() !== at) return null;
      const answer = await fetch(src, { headers: { authorization: `Bearer ${bearer}`, accept: FACE_TYPES.join(', ') }, ...sealed });
      const type = answer.headers.get('content-type')?.split(';', 1)[0].trim().toLowerCase();
      if (!answer.ok || !FACE_TYPES.includes(type) || Number(answer.headers.get('content-length') ?? 0) > FACE_BYTES) return null;
      const bytes = new Uint8Array(await answer.arrayBuffer());
      if (bytes.length === 0 || bytes.length > FACE_BYTES) return null;
      let binary = '';
      for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
      return `data:${type};base64,${btoa(binary)}`;
    } catch {
      return null;
    }
  }

  /** Asks `at`'s server to end each refresh token its record still holds to be ended, and forgets those it answered for. */
  async function retire(at) {
    const wait = retireWaits.get(at);
    if (wait && wait.until > now()) return;
    const kept = await record(at).catch(() => null);
    if (!kept?.retire.length) return;
    const told = [];
    let again = false;
    try {
      const { revoke } = await server(at);
      for (const refresh of kept.retire) {
        const answer = await fetch(revoke, { method: 'POST', headers: form, body: revokeBody({ refresh }), ...sealed }).catch(() => null);
        // Ended only on the server's word: a 2xx (RFC 7009 answers 200 for a token it no longer knows), or a refusal
        // that will never change. A 408, a 429, its own trouble or no answer is asked again, later each time.
        const error = answer?.status === 400 ? (await answer.json().catch(() => null))?.error : null;
        if (answer?.ok || RETIRE_FINAL.includes(error)) told.push(refresh);
        else again = true;
      }
    } catch { again = true; }
    if (again) {
      const ms = Math.min(wait ? wait.ms * 2 : RETIRE_FIRST_WAIT_MS, RETIRE_LONGEST_WAIT_MS);
      retireWaits.set(at, { until: now() + ms, ms });
    } else retireWaits.delete(at);
    if (told.length) await edit(at, (was) => (was ? { ...was, retire: was.retire.filter((refresh) => !told.includes(refresh)) } : was)).catch(() => undefined);
  }

  /**
   * What `at` offers by its metadata, in one read with a deadline (its body included): `signIn`
   * (`impeccable_sign_in_open`) and `live` (`impeccable_live_offered`), each off unless it says so. Null when the
   * server was not heard: no answer in time, or its own trouble (a 5xx).
   * `impeccable_sign_in_offered` is the released CLIs' install pitch, false for good (REN-3177): never read here.
   */
  let offering = null;
  function offers(at) {
    // One read for `available()` and `liveOffered()`: positive offers are shared across statuses; negative or unread are not pinned.
    if (offering?.at === at && (offering.until === undefined || offering.until > now())) return offering.read;
    const read = readOffers(at);
    const one = { at, read };
    offering = one;
    void read.then((heard) => {
      if (heard && heard.signIn) one.until = now() + OFFERS_SHARED_MS;
      else if (offering === one) offering = null;
    });
    return read;
  }
  async function readOffers(at) {
    try {
      const meta = await within(fetch(metadataUrl(at), { headers: { accept: 'application/json' }, credentials: 'omit', redirect: 'error' }));
      if (!meta.ok) return meta.status >= 500 ? null : OFFERS_OFF;
      const json = await within(meta.json());
      // Prefer `impeccable_extension_sign_in` when present; fall back to `impeccable_sign_in_open` on older servers.
      const signIn = typeof json?.impeccable_extension_sign_in === 'boolean'
        ? json.impeccable_extension_sign_in
        : json?.impeccable_sign_in_open === true;
      return { signIn, live: json?.impeccable_live_offered === true, reviewer: json?.impeccable_reviewer_sign_in === true };
    } catch {
      return null;
    }
  }

  /** Bumped on every sign-in, sign-out, and revoked refresh so an in-flight `/setup` read never leaks across accounts. */
  let accountGen = 0;
  /** Whether this account has Loop connected on `at` (`/setup`), cached per issuer with a short retry on unknown. */
  let loopStatus = null;
  function readLoopInstalled(at) {
    const gen = accountGen;
    if (loopStatus?.at === at && loopStatus.gen === gen && (loopStatus.until === undefined || loopStatus.until > now())) return loopStatus.read;
    const pending = read(at, '/setup').then((setup) => {
      if (accountGen !== gen || issuer() !== at) return null;
      const place = Array.isArray(setup?.places) ? setup.places.find((p) => p?.kind === 'loop') : null;
      if (place?.state === 'on' || place?.state === 'quiet') return true;
      if (place?.state === 'off') return false;
      return null;
    }, () => null);
    const one = { at, gen, read: pending };
    loopStatus = one;
    void pending.then((heard) => {
      if (loopStatus === one && accountGen === gen) one.until = now() + (heard === null ? LOOP_CHECK_RETRY_MS : LOOP_CHECK_MS);
    });
    return pending;
  }

  return {
    /**
     * Whether sign-in may be offered here: determined from the server's OAuth metadata (`impeccable_extension_sign_in`,
     * falling back to `impeccable_sign_in_open` on older servers) without sending unauthenticated `/me` 401 probes.
     * Null when the server was not heard (no answer in time, or a 5xx): not known yet, so the panel asks again.
     */
    async available() {
      try {
        return (await offers(issuer()))?.signIn ?? null;
      } catch {
        return null;
      }
    },

    /** Whether the server in use offers Live (`impeccable_live_offered: true` in its metadata). Missing or an error: no. */
    async liveOffered() { return (await offers(issuer()))?.live === true; },

    /** Whether Loop is connected on the server in use (`true` on/quiet, `false` off, `null` unavailable or unread). */
    async loopInstalled() { return readLoopInstalled(issuer()); },

    /**
     * Whether the server in use has the store reviewer's sign-in open now (`impeccable_reviewer_sign_in: true`), so
     * the reviewer link shows only during a review window. Missing or an error: no.
     */
    async reviewerOffered() { return (await offers(issuer()))?.reviewer === true; },

    /** Whether the grant kept for the server in use holds `scope`, as the token server last said. */
    async holds(scope) { return (await grantOf(issuer()))?.scope?.split(' ').includes(scope) === true; },

    /** Whether a sign-in to the server in use would ask for `scope`: the server lists it. */
    async asks(scope) { try { return (await server(issuer())).scope.split(' ').includes(scope); } catch { return false; } },

    /**
     * A Live request (`/live/…`, `body` posted as JSON) with the access token: the server's Response, its body a stream
     * the caller reads, or null when nothing could be sent. `signal` cancels it, so the server stops drawing. Each
     * request carries its own idempotency key, the same on a retry after a refresh, so the server admits it once.
     */
    async live(path, body, signal) {
      if (!/^\/live\/[a-z]+(?:-[a-z]+)*$/.test(path)) return null;
      const answer = await send(issuer(), path, body, 'POST', signal, { 'idempotency-key': crypto.randomUUID() });
      return answer?.status === 401 ? null : answer;
    },

    /**
     * Picks up where a worker that was ended left the server in use: a sign-in window that went with it is a sign-in
     * that did not happen, and what is still to be ended is asked again (not waited for).
     */
    async recover() {
      const at = issuer();
      // A sign-in over a kept grant whose window went with the worker leaves that grant as it was.
      await edit(at, (was) => {
        if (was?.state === 'signing-in') return to('signed-out')(was);
        if (!was?.pending) return was;
        const { pending: _pending, ...kept } = was;
        return kept;
      });
      void retire(at);
    },

    /** Asks the server in use again to end what it has yet to (not waited for). */
    retry() { void retire(issuer()); },

    /**
     * Who is signed in: `{ email, name, pro, widths, ownApp }`, or null. `pro` is the server's word alone: true only when it
     * says so. `widths`: its walk door takes the width the person picked; `ownApp`: an app persona's app beside
     * its slug. On a final 401 while still signed in, backs off exponentially in minutes (honoring `Retry-After`)
     * until sign-in, sign-out, or the cooldown expires.
     */
    async me() {
      const at = issuer();
      const gen = accountGen;
      const cooling = await readMeBackoff(at);
      if (cooling && cooling.until > now()) return null;
      const answer = await send(at, '/me');
      if (!answer) return null;
      if (answer.status === 401) {
        if (accountGen === gen && issuer() === at && await grantOf(at)) {
          const streak = (cooling?.streak ?? 0) + 1;
          const retryMs = parseRetryAfterMs(answer.headers?.get?.('retry-after'), now());
          const expMs = Math.min(ME_BACKOFF_FIRST_MS * (2 ** (streak - 1)), ME_BACKOFF_MAX_MS);
          await writeMeBackoff(at, { streak, until: now() + Math.max(retryMs, expMs) });
        } else if (accountGen === gen && issuer() === at) {
          await writeMeBackoff(at, null);
        }
        return null;
      }
      if (answer.status < 200 || answer.status >= 300) return null;
      if (accountGen === gen && issuer() === at) await writeMeBackoff(at, null);
      const me = await answer.json().catch(() => null);
      return typeof me?.email === 'string' ? { email: me.email, name: typeof me.name === 'string' ? me.name : '', pro: me.pro === true, widths: me.widths === true, ownApp: me.ownApp === true, ownTraits: me.ownTraits === true, ...planLineOf(me.planLine), ...(me.reviewer === true ? { noApp: true } : {}) } : null;
    },

    /**
     * The signed-in person's personas, `[{ name, role, slug?, mine?, face? }]`, or null. `url`: the tab's address, for
     * the personas of the app there, else the six defaults (the server matches by host). `app`: one app's
     * (`{ workspace, repo, app }`) instead. `face`: the face sheet as a `data:` address, for those with one stored.
     * `faceless`: the slugs still waiting for a face (the person's own, or a default not drawn yet): only theirs are fetched (the panel's re-asks).
     */
    async personas({ url, app, faceless } = {}) {
      const at = issuer();
      const one = appOf(app);
      // `can`: this extension reads a page out (`hears`), so the server lists a persona who hears it too.
      const query = `?${new URLSearchParams({ ...(one ? { workspace: app.workspace, repo: app.repo, app: app.app } : url ? { url } : {}), can: 'hears' })}`;
      const list = await read(at, `/personas${query}`);
      const rows = rowsOf(list, 'personas', (p) => typeof p?.name === 'string')?.slice(0, 100);
      if (!rows) return null;
      const only = Array.isArray(faceless) ? faceless : null;
      const faces = await Promise.all(rows.map((p) => (!only || only.includes(p.slug) ? faceOf(at, p.face) : null)));
      return rows.map((p, i) => ({ ...personaOf(p), ...(faces[i] ? { face: faces[i] } : {}) }));
    },

    /**
     * History: the person's own journeys, newest first, `[{ id, task, persona: { name, face? }, at, outcome, ending, issues, repo, url, reviewIncomplete }]`,
     * or null. A row opens its `url`, so only one of our app's outing pages (walks/handoff.js) is kept. `repo`: the
     * `owner/name` it ran on, as the terminal's list names it; null for one on the person's own site. `reviewIncomplete`:
     * its review didn't finish, so `issues` is the walk's own count. `id`: that one journey alone (the end screen's re-read).
     */
    async journeys({ id } = {}) {
      const at = issuer();
      const list = await read(at, typeof id === 'string' && id ? `/journeys?id=${encodeURIComponent(id)}` : '/journeys');
      const rows = rowsOf(list, 'journeys', (j) => typeof j?.id === 'string' && typeof j.task === 'string' && typeof j.persona?.name === 'string'
        && Number.isFinite(j.at) && OUTCOMES.includes(j.outcome) && typeof j.url === 'string' && isOutingPage(j.url))?.slice(0, 100);
      if (!rows) return null;
      // One fetch per face, however many of the person's journeys it walked.
      const faces = new Map();
      const faceFor = (face) => { if (!faces.has(face?.src)) faces.set(face?.src, faceOf(at, face)); return faces.get(face?.src); };
      // The end screen's re-read draws no face.
      const drawn = await Promise.all(rows.map((j) => (id ? null : faceFor(j.persona.face))));
      return rows.map((j, i) => ({ id: j.id, task: j.task.slice(0, 2000), persona: { name: j.persona.name.slice(0, 120), ...(drawn[i] ? { face: drawn[i] } : {}) },
        at: j.at, outcome: j.outcome, ending: ENDINGS.includes(j.ending?.outcome) ? j.ending.outcome : null, issues: Number.isInteger(j.issues) && j.issues > 0 ? j.issues : 0,
        repo: typeof j.repo === 'string' && REPO.test(j.repo) ? j.repo : null, url: j.url, reviewIncomplete: j.reviewIncomplete === true }));
    },

    /** The person's apps, `[{ workspace, repo, app, name }]`, or null. */
    async apps() {
      const list = await read(issuer(), '/apps');
      return rowsOf(list, 'apps', (a) => appOf(a))?.slice(0, 50)
        .map((a) => ({ workspace: a.workspace, repo: a.repo, app: a.app, name: typeof a.name === 'string' && a.name ? a.name.slice(0, 80) : `${a.repo}/${a.app}` })) ?? null;
    },

    /**
     * The check-in: the server hears Chrome is open, and answers the journeys an agent asked for that wait
     * for the person's Start, `[{ id, page, persona, site, task, url?, left? }]` (at most 3), or null. `url`: where the walk
     * starts, when the server says; `left`: ms until it ends if Chrome hasn't begun it. `auto`: this build can start a journey on its own on a site the person always
     * allows, which the server tells the agent; it also acts on the person's `grant` given where the journey
     * was started (`{ allow: 'once' | 'always', origin }`, only for the journey's own start) and answers a Yes/No
     * from there (`answer`), which the server tells the agent too.
     */
    async waiting({ auto = false } = {}) {
      const list = await read(issuer(), auto ? '/waiting?auto=1&grants=1&q=1' : '/waiting');
      // Short enough for one line of a notice.
      const text = (value, max) => (typeof value !== 'string' ? '' : value.length > max ? `${value.slice(0, max - 1)}…` : value);
      // The oldest three, then any later one the person already allowed for its own start: it starts with no notice, so
      // it never waits behind three it can't overtake. Never more than a few.
      return rowsOf(list, 'journeys', (j) => typeof j?.id === 'string' && WAITING_ID.test(j.id) && typeof j.page === 'string' && j.page.length <= 2048, 'waiting')
        ?.map((j) => ({ id: j.id, page: j.page, persona: text(j.persona, 40), site: text(j.site, 60), task: text(j.task, 120), ...(typeof j.url === 'string' && j.url.length <= 2048 ? { url: j.url } : {}), ...(journeyGrant(j.grant, j.url) ? { grant: journeyGrant(j.grant, j.url) } : {}), ...(leftOf(j.left) ? { left: j.left } : {}) }))
        .filter((j, at) => at < 3 || j.grant).slice(0, WAITING_MOST) ?? null;
    },

    /**
     * The Yes or No given where journey `id` was started (chat or the terminal) to the question it stands on now:
     * `{ ok: true, answer }` with `answer` null or `{ ask, question, value: 'yes' | 'no', q? }` (`q`: the question it was
     * given to), `carryOn` (`{ origin, at }`)
     * when the person said there they have signed in at the sign-in it is paused at, and `left`, ms until the walk ends
     * if nobody answers what it stands on (a question or a sign-in), `{ ok: false, gone: true }`
     * when the server has no such journey of this person's, or `{ ok: false }` when it could not be asked.
     */
    async answer(id) {
      if (typeof id !== 'string' || !WAITING_ID.test(id)) return { ok: false, gone: true };
      const at = issuer();
      const answer = await call(at, `/journeys/${id}/answer`).catch(() => undefined);
      // No such journey, or a fresh token refused too: asked no more.
      if (answer?.status === 404 || answer?.status === 401) return { ok: false, gone: true };
      // Nothing sent: signed out (the grant ended) or another server now is asked no more. A sign-in still kept, whose
      // token server failed for a moment, is asked again.
      if (answer === null && (issuer() !== at || !(await grantOf(at).catch(() => null)))) return { ok: false, gone: true };
      if (answer?.status !== 200) return { ok: false };
      const given = answer.json?.answer;
      const read = given && typeof given.ask === 'string' && typeof given.question === 'string' && (given.value === 'yes' || given.value === 'no');
      const carry = answer.json?.continue;
      const carryOn = carry && typeof carry.at === 'string' && typeof carry.origin === 'string' && originOnly(carry.origin) ? { origin: carry.origin, at: carry.at } : null;
      const q = typeof given?.q === 'string' && /^[A-Za-z0-9_-]{8,40}$/.test(given.q) ? { q: given.q } : {};
      const left = answer.json?.left;
      return { ok: true, answer: read ? { ask: given.ask, question: given.question, value: given.value, ...q } : null, ...(carryOn ? { carryOn } : {}), ...(leftOf(left) ? { left } : {}) };
    },

    /**
     * Starts a journey an agent asked for, with no page and no press (REN-3189): the server hands over the same block
     * its page would. `{ ok: true, handoff, sees? }`, or `{ ok: false, why }`: `gone` (no such journey for this person,
     * or no longer waiting), `not-pro`, `no-write`, `address`, `failed`.
     */
    async startWaiting(id) {
      if (!WAITING_ID.test(id)) return { ok: false, why: 'gone' };
      const answer = await call(issuer(), `/waiting/${id}/start`, undefined, 'POST').catch(() => null);
      const handoff = answer?.status === 200 ? answer.json?.block : null;
      if (handoff && typeof handoff === 'object') return { ok: true, handoff, ...(typeof answer.json.sees === 'string' ? { sees: answer.json.sees } : {}) };
      if (answer?.status === 404 || answer?.status === 409) return { ok: false, why: 'gone' };
      if (answer?.status === 403) return { ok: false, why: answer.json?.error === 'no-write' ? 'no-write' : 'not-pro' };
      if (answer?.status === 422) return { ok: false, why: 'address' };
      return { ok: false, why: 'failed' };
    },

    /** Tells the server this browser is asking the person to allow `host` for a waiting journey, for the agent to hear. `{ ok }`. */
    async askWaiting(id, host) {
      if (!WAITING_ID.test(id) || typeof host !== 'string' || !host || host.length > 255) return { ok: false };
      const answer = await call(issuer(), `/waiting/${id}/ask`, { host }, 'POST').catch(() => null);
      return { ok: answer?.status === 204 };
    },

    /** Tells server `at` (the one in use, unless said) the person said Not now to a waiting journey. A 404 is one already gone. `{ ok }`. */
    async decline(id, at = issuer()) {
      if (!WAITING_ID.test(id)) return { ok: false };
      const answer = await call(at, `/waiting/${id}/decline`, undefined, 'POST').catch(() => null);
      return { ok: answer?.status === 204 || answer?.status === 404 };
    },

    /**
     * Asks the server to make the person a persona of their own from `description`, on `device` and with `disability`
     * where the person picked them. The same `requestId` sent again
     * is answered with the persona it made, never a second. `{ ok: true, persona }`, or `{ ok: false, why }`: `short`,
     * `scope` (signed in before personas could be created), `unavailable`, `limit` (with the server's `max`), `quota`,
     * `failed`.
     */
    async createPersona({ description, device, disability, requestId }) {
      const answer = await call(issuer(), '/personas', { description, ...(device ? { device } : {}), ...(disability ? { disability } : {}), requestId }).catch(() => null);
      const made = [200, 201].includes(answer?.status) ? answer.json?.persona : null;
      if (typeof made?.name === 'string' && SLUG.test(made.slug)) return { ok: true, persona: personaOf({ ...made, mine: true }) };
      if (answer?.status === 400 && answer.json?.field === 'description') return { ok: false, why: 'short' };
      if (answer?.status === 403 && answer.json?.error === 'insufficient_scope') return { ok: false, why: 'scope' };
      if (notPro(answer)) return { ok: false, why: 'not-pro' };
      if (answer?.status === 409 && Number.isInteger(answer.json?.max)) return { ok: false, why: 'limit', max: answer.json.max };
      return { ok: false, why: CREATE_WHY[answer?.status] ?? 'failed' };
    },

    /** Removes one of the person's own personas. A 404 is one already gone. `{ ok }`. */
    async removePersona(slug) {
      if (!SLUG.test(slug)) return { ok: false };
      const answer = await call(issuer(), `/personas/mine/${slug}`, undefined, 'DELETE').catch(() => null);
      return { ok: answer?.status === 204 || answer?.status === 404 };
    },

    /**
     * Asks the server to start a walk of the person's tab (`{ persona, task, url }`). `{ ok: true, handoff }` with the
     * block it answered, or `{ ok: false, why }`: `unavailable` (no such door yet), `scope` (signed in before walks
     * could be started), `failed`.
     */
    async startWalk(body) {
      // `can`: this extension reads a page out, so a persona who hears it may walk here (as `personas` says).
      const answer = await call(issuer(), '/walks?can=hears', body).catch(() => null);
      const named = namedRefusal(answer);
      if (named) return { ok: false, why: named };
      if (answer?.status === 404) return { ok: false, why: 'unavailable' };
      if (notPro(answer)) return { ok: false, why: 'not-pro' };
      if (answer?.status === 403 && answer.json?.error === 'insufficient_scope') return { ok: false, why: 'scope' };
      if (answer?.status === 429) return { ok: false, why: 'too-many' };
      const handoff = answer && answer.status >= 200 && answer.status < 300 ? answer.json?.handoff : null;
      if (!handoff || typeof handoff !== 'object') return { ok: false, why: answer?.json?.error === 'bad-plan' ? 'plan' : 'failed' };
      // The walk's page, where its results are: beside the block, which takes no key it does not know.
      return { ok: true, handoff, ...(typeof answer.json.walkUrl === 'string' ? { walkUrl: answer.json.walkUrl } : {}) };
    },

    /** Calls off a walk the server made that this browser then refused to start, so it does not wait out its browser and block the next. `{ ok }`; a 404 is one already gone. */
    async cancelWalk(id) {
      if (typeof id !== 'string' || !WAITING_ID.test(id)) return { ok: false };
      const answer = await call(issuer(), `/walks/${id}/cancel`, undefined, 'POST').catch(() => null);
      return { ok: answer?.status === 204 || answer?.status === 404 };
    },

    /**
     * Asks the server for a short plan of a walk (`{ persona, task, url }`). `{ ok: true, plan }`, or `{ ok: false, why }` as
     * `startWalk`. `early`: asked before the person sent the task, as they paused writing it; a server that doesn't know
     * the word plans it all the same.
     */
    async planWalk(body, { early = false } = {}) {
      const answer = await call(issuer(), `/walks/plan?can=hears${early ? '&early=1' : ''}`, body).catch(() => null);
      const named = namedRefusal(answer);
      if (named) return { ok: false, why: named };
      if (answer?.status === 404) return { ok: false, why: 'unavailable' };
      if (notPro(answer)) return { ok: false, why: 'not-pro' };
      if (answer?.status === 403 && answer.json?.error === 'insufficient_scope') return { ok: false, why: 'scope' };
      if (answer?.status === 429) return { ok: false, why: 'too-many' };
      if (answer?.status === 502) return { ok: false, why: 'no-plan' };
      const plan = answer && answer.status >= 200 && answer.status < 300 ? planOf(answer.json?.plan) : null;
      return plan ? { ok: true, plan } : { ok: false, why: 'failed' };
    },

    /** Opens the sign-in window and keeps the grant it ends in. Resolves to whether it did, or why not. */
    async signIn({ reviewer = false } = {}) {
      const at = issuer();
      const { authorize, scope } = await server(at);
      const verifier = randomText();
      const state = randomText();
      // Signed in already (a sign-in that adds a scope): the grant stays until the new one replaces it.
      const signedIn = (was) => SIGNED_IN.includes(was?.state) && typeof was.refresh === 'string';
      await edit(at, (was) => (signedIn(was) ? { ...was, pending: { state } } : to('signing-in', { pending: { state } })(was)));
      const ours = (was) => was?.pending?.state === state && (was.state === 'signing-in' || signedIn(was));
      // Over without a grant: signed out as before, or, over a kept grant, that grant as it was.
      const over = (why) => edit(at, (was) => {
        if (!ours(was)) return was;
        if (was.state === 'signing-in') return to('signed-out')(was);
        const { pending: _pending, ...kept } = was;
        return kept;
      }).then(() => ({ ok: false, why }));
      // A window the person closed, or one that never opened, rejects.
      const returned = await launch(authorizeUrl({ endpoint: authorize, issuer: at, redirectUri, state, scope, challenge: await challengeFor(verifier), reviewer })).catch(() => null);
      if (returned === null) return over('cancelled');
      // The server in use changed while the window was open: this sign-in was for another one, and is dropped.
      if (issuer() !== at) return over('server');
      const back = readCallback(returned, { redirectUri, state, issuer: at });
      if (!back.ok) return over(back.why);
      // Only the sign-in still waiting on disk: a window that comes back after another sign-in began is not it.
      if (!ours(await record(at))) return { ok: false, why: 'pending' };
      const traded = await trade(at, codeBody({ code: back.code, verifier, redirectUri, issuer: at }));
      if (!traded.tokens) return over('token');
      // A token answer that says nothing of scope granted what was asked (RFC 6749 §5.1); a narrower one it says wins.
      const tokens = { ...traded.tokens, scope: traded.tokens.scope ?? scope };
      return (await keep(at, 'signing-in', tokens, ours)) ? { ok: true } : { ok: false, why: 'pending' };
    },

    /** Signs this browser out of the server in use at once; the server is asked to end the grant after, not waited for. */
    async signOut() {
      const at = issuer();
      accountGen++;
      if (access?.issuer === at) access = null;
      if (loopStatus?.at === at) loopStatus = null;
      await writeMeBackoff(at, null);
      await edit(at, (was) => (was ? { state: 'signing-out', retire: [...was.retire, ...(SIGNED_IN.includes(was.state) && was.refresh ? [was.refresh] : [])] } : null));
      void retire(at);
    },

    /** Whether a grant is kept for the server in use. */
    async signedIn() { return (await grantOf(issuer())) !== null; },
  };
}
