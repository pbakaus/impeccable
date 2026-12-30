// Live via Loop (REN-2916): the extension's end of the channel to Loop (account/live/loop.js) on a stubbed Chrome with a
// fake Loop, and the outbound serializer (account/live/outbound.js) and the pill's hand-off in a real Chrome. What it
// guards: with Loop absent or refusing, the pill hears nothing; the account is proved through our server before anything
// else, and a channel goes with the account; Loop owns only a snapshot it was sent, for a lease that lapses; commands run
// once, only for what the person saw; versions only for the current draw; and nothing secret or active leaves in a draw.
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { hostFor, LEASE_MS } from '../extension/account/live/loop.js';
import { isLoopLiveOrigin } from '../extension/walks/guard.js';

const tick = (ms = 5) => new Promise((resolve) => setTimeout(resolve, ms));
const NONCE = 'n'.repeat(32);

/** A stubbed Chrome with one focused window whose active tab is `url`, and Loop as `loop` says (absent or there). */
function world({ url = 'http://localhost:5173/', loop = 'there', installed = null, loopInstalled = false, os = 'mac', local = {} } = {}) {
  const heard = { focus: [], bounds: [], activated: [], updated: [], message: [] };
  const toPill = [];
  const started = [];
  const toLoop = [];
  const assertions = [];
  const ports = [];
  let setupCalls = 0;
  const pill = { answer: (m) => (m.cmd ? { outcome: 'done', ...(m.cmd.drawId ? { drawId: m.cmd.drawId } : {}) } : m.report ? { state: {} } : m.own || m.renew ? { ok: true } : {}) };
  let fromLoop = null;
  let disconnect = null;
  let t = 1_000_000;
  const clock = { now: () => t, pass: (ms) => { t += ms; } };
  const win = { id: 1, focused: true, left: 0, top: 25, width: 1440, height: 875 };
  const tab = { id: 7, url, title: 'Fernbook' };
  let ready = true;
  globalThis.chrome = {
    runtime: {
      id: 'ext', lastError: undefined,
      ...(os !== null ? { async getPlatformInfo() { return { os }; } } : {}),
      onMessage: { addListener: (f) => heard.message.push(f) },
      connectNative(name) {
        const port = {
          name, onMessage: { addListener: (f) => { fromLoop = f; } }, onDisconnect: { addListener: (f) => { port.gone = f; disconnect = f; } },
          postMessage: (m) => toLoop.push(m), disconnect() { port.closed = true; },
        };
        ports.push(port);
        // Chrome's own words: a host not installed (or not among `installed`), or one that started and exited at once.
        const error = loop === 'absent' || (installed && !installed.includes(name)) ? 'Specified native messaging host not found.' : loop === 'exits' ? 'Native host has exited.' : null;
        if (error) setTimeout(() => { chrome.runtime.lastError = { message: error }; port.gone?.(); chrome.runtime.lastError = undefined; }, 0);
        return port;
      },
    },
    storage: { local: {
      async get(key) { return { [key]: local[key] }; },
      async set(values) { Object.assign(local, values); },
    } },
    windows: { WINDOW_ID_NONE: -1, onFocusChanged: { addListener: (f) => heard.focus.push(f) }, onBoundsChanged: { addListener: (f) => heard.bounds.push(f) }, async getLastFocused() { return { ...win }; } },
    tabs: {
      onActivated: { addListener: (f) => heard.activated.push(f) }, onUpdated: { addListener: (f) => heard.updated.push(f) },
      async query() { return [{ ...tab }]; },
      async get(tabId) { return { ...tab, id: tabId, windowId: win.id }; },
      async captureVisibleTab() { return 'data:image/png;base64,AAAA'; },
      async sendMessage(tabId, message, options) { toPill.push([tabId, options?.documentId, message.liveLoop]); return pill.answer(message.liveLoop); },
    },
    webNavigation: { async getFrame({ tabId }) { return { url: tab.url, documentId: `doc-${tabId}` }; } },
  };
  const session = {
    async live(path, body) { assertions.push([path, body]); return new Response(JSON.stringify({ assertion: 'asrt-1' }), { status: 200 }); },
    async loopInstalled() { setupCalls++; return typeof loopInstalled === 'function' ? loopInstalled() : loopInstalled; },
  };
  const say = async (m) => { fromLoop?.(m); await tick(); };
  /** A message from the pill in tab 7's document, as Chrome would hand it to the worker. */
  const fromPill = async (liveLoop, sender = {}) => {
    let answer;
    for (const f of heard.message) f({ liveLoop }, { id: 'ext', frameId: 0, tab: { id: 7, title: 'Fernbook' }, documentId: 'doc-7', url: tab.url, ...sender }, (a) => { answer = a; });
    await tick();
    return answer;
  };
  const focusTo = async (windowId = 1) => { for (const f of heard.focus) f(windowId); await tick(80); };
  const lastState = () => toLoop.filter((m) => m.type === 'state').at(-1);
  return { crops: [], checks: [], clears: [], whys: [], notices: [], heard, toPill, started, toLoop, assertions, say, fromPill, clock, session, win, tab, pill, focusTo, lastState, setReady: (v) => { ready = v; }, live: async () => (ready === true ? 'ready' : ready || null), port: () => ports.at(-1), ports, local, setupCalls: () => setupCalls };
}

async function serve(w, issuer = () => 'https://api.impeccable-staging.style', { probe = false } = {}) {
  const { serveLoop } = await import(`../extension/account/live/loop.js?${Math.random()}`);
  // The note's picture: the visible tab's part under the pick, here 600 bytes counting up, 30×20.
  const crop = async (shot, rect, viewport) => (w.crops.push([shot, rect, viewport]), { data: Uint8Array.from({ length: 600 }, (_, i) => i % 256), w: 30, h: 20 });
  // Check (background/service-worker.js `checkTab`): what it was asked, and an answer as checkTab gives one.
  const checkPick = async (tabId, options) => { w.checks.push([tabId, options]); return { ok: true, rows: [], checked: ['design', 'alignment', 'optical'], missed: [] }; };
  const served = serveLoop({ session: w.session, chosen: Promise.resolve(), issuer, live: w.live, start: async (tabId) => { w.started.push(tabId); return `doc-${tabId}`; }, notice: (front, why) => { w.notices.push([front, why]); w.whys.push(why); }, probe, now: w.clock.now, crop, checkPick, clearPick: (tabId, turn) => { w.clears.push([tabId, turn]); }, checkTurn: () => 41 });
  await tick(20);
  return served;
}

/** Through the handshake to a welcomed channel. */
async function welcomed(w) {
  await w.say({ type: 'challenge', nonce: NONCE });
  await w.say({ type: 'welcome', proto: 1 });
}

/** Welcomed, and the focused tab owned by Loop under `ownerGen`. */
async function owned(w, ownerGen = 1) {
  await welcomed(w);
  await w.say({ type: 'own', ownerGen, rev: w.lastState().rev });
}

describe('Live via Loop: the extension’s end', () => {
  it('names the host for the server in use, and takes loopback apps only', () => {
    assert.equal(hostFor('https://api.impeccable.style'), 'style.impeccable.loop_live');
    assert.equal(hostFor('https://api.impeccable-staging.style'), 'style.impeccable.loop_live_staging');
    assert.equal(hostFor('http://api.localhost:8787'), 'style.impeccable.loop_live_dev', 'a local stack: an unsigned dev Loop');
    for (const yes of ['http://localhost:5173/', 'http://127.0.0.1:3000/x', 'http://[::1]:8080/', 'http://shop.localhost/']) assert.equal(isLoopLiveOrigin(yes), true, yes);
    for (const no of ['http://app.localhost/app/x', 'http://api.localhost/', 'http://192.168.1.4:3000/', 'http://fern.test/', 'https://example.com/', 'http://localhost:5173/app/oauth/authorize?x=1', 'file:///x.html']) assert.equal(isLoopLiveOrigin(no), false, no);
  });

  it('with Loop absent, says hello once, the pill hears nothing, and focus changes don’t knock again for a while', async () => {
    const w = world({ loop: 'absent' });
    await serve(w);
    await w.focusTo();
    await w.focusTo();
    assert.deepEqual(w.toLoop, [{ type: 'hello', protoMin: 1, protoMax: 1, capabilities: ['keepEcho', 'pickHashV2'] }]);
    assert.deepEqual([w.toPill.filter(([, , m]) => !m.report), w.started, w.assertions], [[], [], []]);
    assert.deepEqual(await w.fromPill({ ownerGen: 1, draw: { element: {}, steer: null } }), { ok: false });
  });

  it('with Loop refusing, closes, leaves the pill alone, and doesn’t ask again for a minute', async () => {
    const w = world();
    await serve(w);
    await w.say({ type: 'refuse', reason: 'update' });
    await w.focusTo();
    assert.equal(w.toLoop.filter((m) => m.type === 'hello').length, 1);
    assert.deepEqual([w.toPill.filter(([, , m]) => !m.report), w.started], [[], []]);
    w.clock.pass(61_000);
    await w.focusTo();
    assert.equal(w.toLoop.filter((m) => m.type === 'hello').length, 2, 'asked again after a minute');
  });

  it('says why Live stays quiet: no Loop (and which one is installed, where the build can switch), Loop closed, refused', async () => {
    const absent = world({ loop: 'absent' });
    await serve(absent);
    assert.deepEqual(absent.whys, [{ loop: 'absent' }], 'a store build only hears that Loop is missing');
    const other = world({ installed: ['style.impeccable.loop_live_staging'] });
    await serve(other, () => 'https://api.impeccable.style', { probe: true });
    await tick(400);
    assert.deepEqual(other.whys, [{ loop: 'absent', found: 'staging' }]);
    const probes = other.ports.filter((p) => p.name !== 'style.impeccable.loop_live');
    assert.ok(probes.every((p) => p.name === 'style.impeccable.loop_live_staging' ? p.closed : true), 'a probe that answered is let go');
    assert.deepEqual(other.toLoop, [{ type: 'hello', protoMin: 1, protoMax: 1, capabilities: ['keepEcho', 'pickHashV2'] }], 'nothing is said on a probe');
    const closed = world({ loop: 'exits' });
    await serve(closed);
    assert.deepEqual(closed.whys, [{ loop: 'closed' }], 'installed, not running: its helper exits at once');
    // Loop opened just after: a look 5 s on knocks again within the back-off, and no sooner.
    closed.clock.pass(1_000);
    await closed.focusTo();
    assert.equal(closed.toLoop.filter((m) => m.type === 'hello').length, 1, 'not straight away');
    closed.clock.pass(4_000);
    await closed.focusTo();
    assert.equal(closed.toLoop.filter((m) => m.type === 'hello').length, 2, 'once a reason shows, a look tries again');
    for (const [reason, why] of [['account', [{ loop: 'account' }]], ['update', [{ loop: 'update' }]], ['protocol', []], ['timeout', []]]) {
      const w = world();
      await serve(w);
      await w.say({ type: 'refuse', reason });
      assert.deepEqual(w.whys, why, reason);
    }
    // Loop there after all: the reason goes once it welcomes us.
    const back = world();
    await serve(back);
    await back.say({ type: 'refuse', reason: 'update' });
    back.clock.pass(61_000);
    await back.focusTo();
    await welcomed(back);
    assert.deepEqual(back.whys, [{ loop: 'update' }, null]);
  });

  it('Loop installed, Live off: no notice (and quiet on unknown setup, non-macOS, or after already shown once)', async () => {
    // Loop is installed for this account, but Live is off so the native host manifest is absent: say nothing.
    const liveOff = world({ loop: 'absent', loopInstalled: true });
    await serve(liveOff);
    liveOff.clock.pass(6_000);
    await liveOff.focusTo();
    assert.deepEqual([liveOff.whys, liveOff.setupCalls(), liveOff.toLoop.length], [[], 1, 1], 'Loop installed with Live off emits no notice and stays on 30s backoff');

    // Setup unreadable or unavailable: fail quiet rather than asking to install Loop.
    const unknown = world({ loop: 'absent', loopInstalled: null });
    await serve(unknown);
    assert.deepEqual(unknown.whys, [], 'unknown setup emits no notice');

    // Non-macOS platform: Loop is macOS-only, so skip /setup and emit no notice.
    const windows = world({ loop: 'absent', loopInstalled: false, os: 'win' });
    await serve(windows);
    assert.deepEqual([windows.whys, windows.setupCalls()], [[], 0], 'non-macOS emits no notice and skips setup check');

    // Missing getPlatformInfo API (older stub): still falls through cleanly.
    const noPlatform = world({ loop: 'absent', loopInstalled: false, os: null });
    await serve(noPlatform);
    assert.deepEqual(noPlatform.whys, [{ loop: 'absent' }]);

    // Once the install notice has been shown, future launches short-circuit before /setup and stay quiet.
    const seen = world({ loop: 'absent', loopInstalled: false, local: { liveLoopAbsentSeen: true } });
    await serve(seen);
    seen.clock.pass(6_000);
    await seen.focusTo();
    assert.deepEqual([seen.whys, seen.setupCalls(), seen.toLoop.length], [[], 0, 1], 'already shown once: no notice, no /setup call, no 5s retry');

    // Pure absent notice itself also stays on the 30s backoff instead of retrying every 5s.
    const first = world({ loop: 'absent', loopInstalled: false });
    await serve(first);
    first.clock.pass(6_000);
    await first.focusTo();
    assert.deepEqual([first.whys, first.toLoop.length], [[{ loop: 'absent' }], 1]);

    // Dev build server mismatch (`found`) still reports which Loop is installed even if setup says Loop is on.
    const mismatch = world({ installed: ['style.impeccable.loop_live_staging'], loopInstalled: true });
    await serve(mismatch, () => 'https://api.impeccable.style', { probe: true });
    await tick(400);
    assert.deepEqual(mismatch.whys, [{ loop: 'absent', found: 'staging' }]);

    // Account A's in-flight /setup answer (`false`) is dropped if the account switches to B (Loop installed) on the same issuer.
    let resolveA;
    let calls = 0;
    const switched = world({
      loop: 'absent',
      loopInstalled: () => (++calls === 1 ? new Promise((resolve) => { resolveA = resolve; }) : true),
    });
    const served = await serve(switched);
    assert.equal(calls, 1, 'account A setup read is in flight');
    const done = served.accountChanging();
    done();
    await tick(80);
    resolveA(false);
    await tick(20);
    assert.deepEqual(switched.whys, [], 'stale account A setup answer never triggers an absent notice for account B');
  });

  it('says a sign-in away in the page in front without asking Loop, again in another page, and lets it go once signed in', async () => {
    const w = world();
    w.setReady('scope');
    await serve(w);
    assert.deepEqual([w.notices, w.toLoop], [[[{ tabId: 7, docId: 'doc-7' }, { loop: 'scope' }]], []]);
    w.tab.id = 8;
    await w.focusTo();
    assert.deepEqual(w.notices.at(-1), [{ tabId: 8, docId: 'doc-8' }, { loop: 'scope' }], 'a page that came to the front since is told too');
    w.setReady(true);
    await w.focusTo();
    assert.deepEqual([w.notices.slice(-2), w.toLoop.filter((m) => m.type === 'hello').length], [[[{ tabId: 7, docId: 'doc-7' }, null], [{ tabId: 8, docId: 'doc-8' }, null]], 1], 'cleared in the tab behind too');
  });

  it('says Loop’s word that no designer is bound, only once welcomed, and lets it go when one is, or with the channel', async () => {
    const o = 'http://localhost:5173';
    const w = world();
    await serve(w);
    await welcomed(w);
    await w.say({ type: 'designer', origin: o, designer: 'none' });
    await w.say({ type: 'designer', origin: o, designer: 'bogus' });
    await w.say({ type: 'designer', origin: o, designer: 'asking' });
    await w.say({ type: 'designer', origin: o, designer: 'none' });
    await w.say({ type: 'refuse', reason: 'protocol' });
    assert.deepEqual(w.whys, [{ designer: 'none', origin: o }, null, { designer: 'none', origin: o }, null], 'asking is on Loop’s own line');
    const early = world();
    await serve(early);
    await early.say({ type: 'designer', origin: o, designer: 'none' });
    assert.deepEqual(early.whys, [], 'before the welcome it ends the channel, and says nothing');
  });

  it('proves the account through our server before anything else, in order, and says where the window is', async () => {
    const w = world();
    await serve(w);
    // A welcome before our assertion ends the channel: no state, no ownership.
    await w.say({ type: 'welcome', proto: 1 });
    assert.equal(w.port().closed, true);
    assert.deepEqual([w.toLoop.filter((m) => m.type === 'state'), w.assertions], [[], []]);
    const v = world();
    await serve(v);
    await v.say({ type: 'challenge', nonce: 'short' });
    assert.equal(v.port().closed, true, 'a nonce out of shape ends it');
    const u = world();
    await serve(u);
    await u.say({ type: 'challenge', nonce: NONCE });
    assert.deepEqual(u.assertions, [['/live/loop-assertion', { nonce: NONCE }]]);
    assert.deepEqual(u.toLoop.at(-1), { type: 'assertion', assertion: 'asrt-1', nonce: NONCE });
    await u.say({ type: 'challenge', nonce: NONCE });
    assert.equal(u.port().closed, true, 'a second challenge ends it');
    const x = world();
    await serve(x);
    await welcomed(x);
    assert.deepEqual(x.toLoop.find((m) => m.type === 'focus'), { type: 'focus', windowBounds: { left: 0, top: 25, width: 1440, height: 875 } });
    const state = x.lastState();
    assert.deepEqual([state.origin, state.tabId, state.docId, state.selGen, state.rev, state.tabLabel, state.versions], ['http://localhost:5173', 7, 'doc-7', 0, 1, 'Fernbook', []]);
  });

  it('names the origin as designer.sock does', async () => {
    const w = world({ url: 'http://[::1]:80/app' });
    await serve(w);
    await welcomed(w);
    assert.equal(w.lastState().origin, 'http://[::1]');
  });

  it('hands the tab over only on own for a snapshot it sent, into that document, and takes it back when the lease lapses', async () => {
    const w = world();
    await serve(w);
    await welcomed(w);
    await w.say({ type: 'own', ownerGen: 4, rev: 99 });
    assert.deepEqual([w.started, w.toPill.filter(([, , m]) => m.own)], [[], []], 'an own for a snapshot never sent changes nothing');
    await w.say({ type: 'own', ownerGen: 4, rev: w.lastState().rev });
    assert.deepEqual([w.started, w.toPill.filter(([, , m]) => m.own)], [[7], [[7, 'doc-7', { ownerGen: 4, own: true, until: LEASE_MS }]]]);
    for (let i = 0; i < 4; i++) { w.clock.pass(1000); await w.say({ type: 'showing', ownerGen: 4, rev: 1 }); }
    assert.equal(w.toPill.filter(([, , m]) => m.renew && m.ownerGen === 4).length, 4, 'the pill’s own clock is renewed too');
    w.clock.pass(LEASE_MS - 500);
    await tick(600);
    assert.equal(w.toPill.filter(([, , m]) => m.own === false).length, 0, 'renewed while Loop shows it');
    w.clock.pass(1000);
    await tick(600);
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 4, own: false, reason: 'lease' }], 'past the lease, ownership pauses');
  });

  it('forwards hashV2 to the pill only when Loop acknowledges pickHashV2 in welcome', async () => {
    const v2 = world();
    await serve(v2);
    await v2.say({ type: 'challenge', nonce: NONCE });
    await v2.say({ type: 'welcome', proto: 1, capabilities: ['pickHashV2'] });
    await v2.say({ type: 'own', ownerGen: 5, rev: v2.lastState().rev });
    assert.deepEqual(v2.toPill.filter(([, , m]) => m.own), [[7, 'doc-7', { ownerGen: 5, own: true, until: LEASE_MS, hashV2: true }]]);
  });

  it('drops the tab the moment Chrome loses focus, but not to Loop’s line holding it', async () => {
    const w = world();
    await serve(w);
    await owned(w, 2);
    await w.say({ type: 'holding', ownerGen: 2 });
    w.win.focused = false;
    await w.focusTo(-1);
    assert.equal(w.toPill.filter(([, , m]) => m.own === false).length, 0, 'typing in Loop’s line is no blur');
    await w.say({ type: 'released', ownerGen: 2 });
    await tick(80);
    assert.deepEqual(w.toLoop.filter((m) => m.type === 'blur').length, 1, 'released, and Chrome isn’t focused: a blur');
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 2, own: false, reason: 'blur' }]);
  });

  it('drops the tab at once when Chrome loses focus, and an older check can’t bring it back', async () => {
    const w = world();
    await serve(w);
    await owned(w, 2);
    w.win.focused = false;
    for (const f of w.heard.focus) f(-1);
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 2, own: false, reason: 'blur' }], 'at once');
    await tick(80);
    assert.deepEqual(await w.fromPill({ ownerGen: 2, draw: { element: {}, steer: null } }), { ok: false });
  });

  it('lets the channel go with the account', async () => {
    const w = world();
    const served = await serve(w);
    await owned(w, 3);
    const resume = served.accountChanging();
    assert.equal(w.port().closed, true);
    // Nothing reconnects while the account is changing; once it has, a fresh channel proves the new one.
    await w.focusTo();
    assert.equal(w.toLoop.filter((m) => m.type === 'hello').length, 1);
    resume();
    await tick(100);
    assert.equal(w.toLoop.filter((m) => m.type === 'hello').length, 2);
    assert.deepEqual(w.toPill.filter(([, , m]) => m.own === false), [[7, 'doc-7', { ownerGen: 3, own: false, reason: 'close' }]]);
    await tick(100);
  });

  it('lets the channel go when Live is no longer the person’s', async () => {
    const v = world();
    await serve(v);
    await owned(v, 3);
    v.setReady(false);
    await v.focusTo();
    assert.equal(v.port().closed, true);
    assert.deepEqual(v.toPill.at(-1), [7, 'doc-7', { ownerGen: 3, own: false, reason: 'close' }]);
  });

  it('runs a command once, only for what the person saw', async () => {
    const w = world();
    await serve(w);
    await owned(w, 3);
    await w.fromPill({ ownerGen: 3, state: { selGen: 2, rev: 5, pick: { name: 'Hero' }, versions: [{ id: 'a', n: 1 }] } });
    const rev = w.lastState().rev;
    const cmd = (over) => w.say({ type: 'cmd', cmdId: `c-${Math.random()}`, ownerGen: 3, docId: 'doc-7', selGen: 2, rev, kind: 'version', variantId: 'a', ...over });
    const acks = () => w.toLoop.filter((m) => m.type === 'ack').map((m) => m.outcome);
    await cmd({ ownerGen: 2 });
    await cmd({ selGen: 1 });
    await cmd({ docId: 'doc-other' });
    await cmd({ kind: 'keep', rev: rev - 1 });
    await cmd({ kind: 'delete' });
    await cmd({});
    assert.deepEqual(acks(), ['refused', 'stale', 'stale', 'stale', 'refused', 'done']);
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 3, cmd: { kind: 'version', variantId: 'a' }, selGen: 2 }]);
    // Two copies at once: one runs.
    const sent = w.toPill.length;
    const same = { type: 'cmd', cmdId: 'same', ownerGen: 3, docId: 'doc-7', selGen: 2, rev, kind: 'letGo' };
    await Promise.all([w.say(same), w.say(same)]);
    assert.equal(w.toPill.length, sent + 1, 'a repeated cmdId runs once');
    assert.deepEqual(acks().slice(-2), ['done', 'done']);
    // A pill's older report is not taken.
    assert.deepEqual(await w.fromPill({ ownerGen: 3, state: { selGen: 9, rev: 4 } }), { ok: false });
  });

  it('sends a draw for the owned pick, takes versions only for that draw, and Keeps it once', async () => {
    const w = world();
    await serve(w);
    await welcomed(w);
    assert.deepEqual(await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '<p>x</p>', css: '' }, steer: null } }), { ok: false }, 'not owned yet');
    await w.say({ type: 'own', ownerGen: 1, rev: w.lastState().rev });
    await w.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 1, pick: { name: 'Hero' }, versions: [] } });
    const first = await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '<p>x</p>', css: '' }, steer: null } });
    assert.equal(first.ok, true);
    assert.equal(w.toLoop.find((m) => m.type === 'draw').steer, null, 'a pick draws with no steer');
    const answer = await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '<p>x</p>', css: 'p { color: red }' }, steer: 'warmer' } });
    const draw = w.toLoop.filter((m) => m.type === 'draw').at(-1);
    assert.deepEqual(answer, { ok: true, drawId: draw.drawId });
    assert.deepEqual([draw.docId, draw.selGen, draw.origin, draw.element.name, draw.steer], ['doc-7', 1, 'http://localhost:5173', 'Hero', 'warmer']);
    assert.deepEqual(w.toLoop.filter((m) => m.type === 'cancel'), [{ type: 'cancel', drawId: first.drawId }], 'a new draw cancels the last');
    // 256 KB in bytes, not characters.
    assert.equal((await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '漢'.repeat(100_000), css: '' }, steer: null } })).why, 'too-big');
    const variants = [{ id: 'v1', n: 1, html: '<p>1</p>', css: '' }, { id: 'v2', n: 2, html: '<p>2</p>' }];
    await w.say({ type: 'versions', drawId: 'someone-else', variants });
    assert.equal(w.toPill.filter(([, , m]) => m.versions).length, 0);
    await w.say({ type: 'versions', drawId: draw.drawId, variants: [...variants, { id: 'big', n: 3, html: 'x'.repeat(70 * 1024) }] });
    assert.deepEqual(w.toPill.find(([, , m]) => m.versions)[2].versions.variants, [{ id: 'v1', n: 1, html: '<p>1</p>', css: '' }, { id: 'v2', n: 2, html: '<p>2</p>', css: '' }]);
    // Keep: acknowledged by the pill for the current draw, then one keep to the designer.
    // A version some of whose styles didn't apply says how many (sanitize.js `scoped`), for Loop's line to say so.
    await w.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 2, pick: { name: 'Hero' }, versions: [{ id: 'v1', n: 1, dropped: 'all' }, { id: 'v2', n: 2, dropped: 2 }] } });
    assert.deepEqual(w.lastState().versions, [{ id: 'v1', n: 1 }, { id: 'v2', n: 2, dropped: 2 }]);
    await w.say({ type: 'cmd', cmdId: 'k1', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'keep', variantId: 'v2' });
    const keeps = w.toLoop.filter((m) => m.type === 'keep');
    assert.equal(keeps.length, 1);
    assert.deepEqual([keeps[0].drawId, keeps[0].variantId], [draw.drawId, 'v2']);
    await w.say({ type: 'keepAck', txId: 'not-ours', outcome: 'applied' });
    assert.equal(w.toPill.filter(([, , m]) => m.keepAck).length, 0, 'an ack for a keep never sent');
    await w.say({ type: 'keepAck', txId: keeps[0].txId, outcome: 'applied' });
    assert.deepEqual(w.toPill.filter(([, , m]) => m.keepAck).at(-1)[2], { ownerGen: 1, keepAck: { txId: keeps[0].txId, drawId: draw.drawId, outcome: 'applied' } });
  });

  it('holds only while Loop keeps saying so, and lets another Chrome window end it at once', async () => {
    const w = world();
    await serve(w);
    await owned(w, 6);
    await w.say({ type: 'holding', ownerGen: 6 });
    w.win.focused = false;
    await w.focusTo(-1);
    assert.equal(w.toPill.filter(([, , m]) => m.own === false).length, 0, 'held');
    // Loop stops saying it holds (the person went to another app): past the lease, Chrome not focused is a blur.
    for (let i = 0; i < 4; i++) { w.clock.pass(1000); await w.say({ type: 'showing', ownerGen: 6, rev: 1 }); }
    await tick(700);
    assert.deepEqual(w.toPill.filter(([, , m]) => m.own === false), [[7, 'doc-7', { ownerGen: 6, own: false, reason: 'blur' }]]);
    const v = world();
    await serve(v);
    await owned(v, 7);
    for (const f of v.heard.focus) f(2);
    assert.deepEqual(v.toPill.at(-1), [7, 'doc-7', { ownerGen: 7, own: false, reason: 'blur' }], 'another window: at once');
    assert.equal((await v.fromPill({ ownerGen: 7, state: { selGen: 1, rev: 1 } })).ok, false);
    await tick(100);
  });

  it('lets go when the pill has let go, and counts a new ownership’s reports afresh', async () => {
    const w = world();
    await serve(w);
    await owned(w, 8);
    await w.fromPill({ ownerGen: 8, state: { selGen: 1, rev: 7, pick: { name: 'Hero' } } });
    w.pill.answer = (m) => (m.renew ? { ok: false } : m.own ? { ok: true } : {});
    await w.say({ type: 'showing', ownerGen: 8, rev: 1 });
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 8, own: false, reason: 'lease' }], 'a refused renewal');
    await w.say({ type: 'own', ownerGen: 9, rev: w.lastState().rev });
    assert.equal((await w.fromPill({ ownerGen: 9, state: { selGen: 2, rev: 1, pick: { name: 'Hero' } } })).ok, true, 'the first report under a new owner');
  });

  it('keeps only the draw it was asked for', async () => {
    const w = world();
    await serve(w);
    await owned(w, 1);
    await w.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 1, pick: { name: 'Hero' } } });
    const first = await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '', css: '' }, steer: null } });
    // The pill answers late, after a newer draw replaced the first.
    let answered;
    w.pill.answer = (m) => (m.cmd ? new Promise((resolve) => { answered = () => resolve({ outcome: 'done', drawId: m.cmd.drawId }); }) : m.own || m.renew ? { ok: true } : {});
    const keeping = w.say({ type: 'cmd', cmdId: 'k', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'keep', variantId: 'v1' });
    await tick();
    assert.equal(w.toPill.at(-1)[2].cmd.drawId, first.drawId, 'the pill is told which draw');
    await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '', css: '' }, steer: 'warmer' } });
    answered();
    await keeping;
    await tick();
    assert.equal(w.toLoop.filter((m) => m.type === 'keep').length, 0);
    assert.equal(w.toLoop.filter((m) => m.type === 'ack').at(-1).outcome, 'stale');
  });

  it('takes no ownership while Chrome has no focus, even once a hold has ended with the lease', async () => {
    const w = world();
    await serve(w);
    await owned(w, 2);
    await w.say({ type: 'holding', ownerGen: 2 });
    w.win.focused = false;
    await w.focusTo(-1);
    // Loop goes quiet: lease and hold end together.
    w.clock.pass(LEASE_MS + 100);
    await tick(700);
    assert.deepEqual(w.toPill.filter(([, , m]) => m.own === false), [[7, 'doc-7', { ownerGen: 2, own: false, reason: 'lease' }]]);
    await w.say({ type: 'own', ownerGen: 3, rev: w.lastState().rev });
    assert.equal(w.toPill.filter(([, , m]) => m.own === true).length, 1, 'no new ownership in the background');
  });

  it('renews no lease past its deadline, tells Loop when focus moves away, and says a Keep only to its own ownership', async () => {
    const w = world();
    await serve(w);
    await owned(w, 4);
    w.clock.pass(LEASE_MS + 1);
    await w.say({ type: 'showing', ownerGen: 4, rev: 1 });
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 4, own: false, reason: 'lease' }], 'a heartbeat after the deadline releases');
    const v = world();
    await serve(v);
    await owned(v, 5);
    const blurs = v.toLoop.filter((m) => m.type === 'blur').length;
    for (const f of v.heard.activated) f({ tabId: 8 });
    assert.equal(v.toLoop.filter((m) => m.type === 'blur').length, blurs + 1, 'a tab switch is a blur at once');
    await tick(100);
    const u = world();
    await serve(u);
    await owned(u, 1);
    await u.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 1, pick: { name: 'Hero' } } });
    await u.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '', css: '' }, steer: null } });
    await u.say({ type: 'cmd', cmdId: 'k', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: u.lastState().rev, kind: 'keep', variantId: 'v1' });
    const [keep] = u.toLoop.filter((m) => m.type === 'keep');
    await u.say({ type: 'own', ownerGen: 2, rev: u.lastState().rev });
    await u.say({ type: 'keepAck', txId: keep.txId, outcome: 'applied' });
    assert.equal(u.toPill.filter(([, , m]) => m.keepAck).length, 0, 'not to the next ownership');
    assert.equal(u.toLoop.filter((m) => m.type === 'cancel').length, 1, 'the old ownership’s draw is cancelled');
  });

  it('notices the active tab arriving at the person’s app', async () => {
    const w = world({ url: 'https://example.com/' });
    await serve(w);
    await tick(80);
    assert.deepEqual(w.toLoop, [], 'not the person’s app: no channel');
    w.tab.url = 'http://localhost:5173/';
    for (const f of w.heard.updated) f(7, { url: w.tab.url }, { id: 7, active: true, url: w.tab.url });
    await tick(100);
    assert.deepEqual(w.toLoop, [{ type: 'hello', protoMin: 1, protoMax: 1, capabilities: ['keepEcho', 'pickHashV2'] }]);
  });

  it('hears no page, no other site, no other document and no older ownership', async () => {
    const w = world();
    await serve(w);
    await owned(w, 5);
    assert.equal(await w.fromPill({ ownerGen: 5, draw: { element: {}, steer: null } }, { url: 'https://example.com/' }), undefined);
    assert.equal(await w.fromPill({ ownerGen: 5, draw: { element: {}, steer: null } }, { id: 'another-extension' }), undefined);
    assert.equal((await w.fromPill({ ownerGen: 5, draw: { element: {}, steer: null } }, { documentId: 'doc-old' })).ok, false);
    assert.equal((await w.fromPill({ ownerGen: 4, state: { selGen: 1, rev: 1 } })).ok, false);
  });

  it('defaults to browse, preserves engine and completed draws across blur/refocus, and hard-closes paused tabs on disconnect or navigation', async () => {
    const w = world();
    const served = await serve(w);
    await owned(w, 1);
    assert.equal(w.lastState().mode, 'browse', 'Loop-owned tab starts in browse mode');
    await w.say({ type: 'cmd', cmdId: 'm-browse', ownerGen: 1, docId: 'doc-7', selGen: 0, rev: w.lastState().rev, kind: 'mode', mode: 'browse' });
    assert.equal(w.toLoop.filter((m) => m.type === 'ack').at(-1).outcome, 'done');
    await w.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 1, mode: 'pick', engine: 'designer', pick: { name: 'Hero' }, versions: [] } });
    const draw = await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '<p>x</p>', css: '' }, steer: null } });
    await w.say({ type: 'versions', drawId: draw.drawId, variants: [{ id: 'v1', n: 1, html: '<p>1</p>', css: '' }] });
    await w.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 2, mode: 'pick', engine: 'designer', pick: { name: 'Hero' }, versions: [{ id: 'v1', n: 1 }], shownVariantId: 'v1' } });
    // Blur pauses without cancelling the completed designer draw; refocus keeps Keep working.
    w.pill.answer = (m) => (m.cmd ? { outcome: 'done', ...(m.cmd.drawId ? { drawId: m.cmd.drawId } : {}) }
      : m.report ? { state: { selGen: 1, mode: 'pick', engine: 'designer', pick: { name: 'Hero' }, versions: [{ id: 'v1', n: 1 }], shownVariantId: 'v1' } }
        : m.own || m.renew ? { ok: true } : {});
    w.win.focused = false;
    await w.focusTo(-1);
    assert.equal(w.toLoop.filter((m) => m.type === 'cancel').length, 0, 'completed draw is not cancelled on blur');
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 1, own: false, reason: 'blur' }]);
    w.win.focused = true;
    await w.focusTo(1);
    assert.deepEqual([w.lastState().mode, w.lastState().versions], ['pick', [{ id: 'v1', n: 1 }]]);
    await w.say({ type: 'own', ownerGen: 2, rev: w.lastState().rev });
    await w.say({ type: 'cmd', cmdId: 'k-after-blur', ownerGen: 2, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'keep', variantId: 'v1' });
    assert.equal(w.toLoop.filter((m) => m.type === 'keep').at(-1)?.drawId, draw.drawId, 'Keep still reaches the designer after blur/refocus');
    // Engine survives blur/refocus; account change hard-closes even while blurred.
    await w.say({ type: 'cmd', cmdId: 'e-instant', ownerGen: 2, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'engine', engine: 'instant' });
    w.pill.answer = (m) => (m.report ? { state: { selGen: 1, mode: 'pick', engine: 'instant', pick: { name: 'Hero' }, versions: [] } } : m.own || m.renew ? { ok: true } : {});
    w.win.focused = false;
    await w.focusTo(-1);
    w.win.focused = true;
    await w.focusTo(1);
    assert.equal(w.lastState().engine, 'instant', 'instant engine survives blur/refocus');
    await w.say({ type: 'own', ownerGen: 3, rev: w.lastState().rev });
    w.win.focused = false;
    await w.focusTo(-1);
    const resume = served.accountChanging();
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 3, own: false, reason: 'close' }], 'paused tab gets hard close on account change');
    resume();
    await tick(80);
    // Navigation hard-closes and clears completed draw + engine.
    w.win.focused = true;
    await w.focusTo(1);
    await welcomed(w);
    await w.say({ type: 'own', ownerGen: 4, rev: w.lastState().rev });
    await w.say({ type: 'cmd', cmdId: 'e-inst-2', ownerGen: 4, docId: 'doc-7', selGen: 0, rev: w.lastState().rev, kind: 'engine', engine: 'instant' });
    assert.equal(w.lastState().engine, 'instant');
    w.pill.answer = (m) => (m.report ? { state: {} } : m.own || m.renew ? { ok: true } : {});
    for (const f of w.heard.updated) f(7, { status: 'loading' }, { id: 7, active: true, url: w.tab.url });
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 4, own: false, reason: 'close' }], 'navigation triggers hard close');
    await tick(80);
    assert.equal(w.lastState().engine, 'designer', 'navigation resets engine to designer');
    // A paused background tab whose URL changes (e.g. history.pushState) is hard-closed so its preview never orphans.
    await w.say({ type: 'own', ownerGen: 5, rev: w.lastState().rev });
    w.win.focused = false;
    await w.focusTo(-1);
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 5, own: false, reason: 'blur' }]);
    for (const f of w.heard.updated) f(7, { url: 'http://localhost:5173/pushed' }, { id: 7, active: false, url: 'http://localhost:5173/pushed' });
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { ownerGen: 5, own: false, reason: 'close' }], 'paused tab gets hard close on pushState/URL update');
  });

  it('checks a pick only for the pill Loop owns, scoped to the selector it names', async () => {
    const w = world();
    await serve(w);
    await owned(w);
    assert.deepEqual((await w.fromPill({ ownerGen: 1, check: { selector: '#hero' } })).checked, ['design', 'alignment', 'optical']);
    assert.deepEqual(await w.fromPill({ ownerGen: 2, check: { selector: '#hero' } }), { ok: false }, 'an older ownership');
    assert.deepEqual(await w.fromPill({ ownerGen: 1, check: { selector: '#hero' } }, { documentId: 'doc-other' }), { ok: false }, 'another document');
    assert.deepEqual(await w.fromPill({ ownerGen: 1, check: {} }), { ok: false, why: 'page' }, 'no selector, no check');
    assert.deepEqual(w.checks, [[7, { selector: '#hero' }]]);
    // Letting go clears what the check left on the page, once: its quiet and marks, and any late answer.
    assert.deepEqual(w.clears, [], 'nothing is cleared while Loop owns the tab');
    await w.fromPill({ ownerGen: 1, closed: true });
    await tick(20);
    assert.deepEqual(w.clears, [[7, 41]], 'only the check Live started');
  });

  it('forwards Impeccable sub-commands, honest drewWith attribution, and compare toggles across the channel', async () => {
    const w = world();
    await serve(w);
    await owned(w, 1);
    await w.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 1, mode: 'pick', engine: 'designer', pick: { name: 'Hero' }, versions: [] } });
    // Invalid sub-command is refused before reaching the pill.
    await w.say({ type: 'cmd', cmdId: 'bad-act', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'steer', text: '', action: 'bogus' });
    assert.equal(w.toLoop.filter((m) => m.type === 'ack').at(-1).outcome, 'refused');
    // Valid sub-command with empty freeform text reaches the pill and the designer draw.
    await w.say({ type: 'cmd', cmdId: 'act-bolder', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'steer', text: '', action: 'bolder' });
    assert.equal(w.toLoop.filter((m) => m.type === 'ack').at(-1).outcome, 'done');
    assert.deepEqual(w.toPill.at(-1)[2].cmd, { kind: 'steer', text: '', action: 'bolder' });
    await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '<p>x</p>', css: '' }, steer: '/bolder', action: 'bolder' } });
    const sentDraw = w.toLoop.filter((m) => m.type === 'draw').at(-1);
    assert.equal(sentDraw.action, 'bolder');
    assert.equal(sentDraw.steer, '/bolder');
    // Honest engine attribution: versions drawn by Instant keep drewWith:'instant' even after switching engine to designer.
    await w.fromPill({
      ownerGen: 1,
      state: { selGen: 1, rev: 2, mode: 'pick', engine: 'instant', drewWith: 'instant', action: 'bolder', canCompare: true, comparing: false, pick: { name: 'Hero' }, versions: [{ id: 'instant-1-1', n: 1 }], shownVariantId: 'instant-1-1' },
    });
    assert.equal(w.lastState().drewWith, 'instant');
    assert.equal(w.lastState().action, 'bolder');
    assert.equal(w.lastState().canCompare, true);
    assert.equal(w.lastState().comparing, undefined);
    await w.say({ type: 'cmd', cmdId: 'flip-eng', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'engine', engine: 'designer' });
    assert.equal(w.lastState().engine, 'designer');
    assert.equal(w.lastState().drewWith, 'instant', 'switching engine does not mislabel Instant versions as designer');
    // Compare toggle command passes through cleanly and state reflects comparing:true.
    await w.say({ type: 'cmd', cmdId: 'cmp-1', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'compare' });
    assert.equal(w.toLoop.filter((m) => m.type === 'ack').at(-1).outcome, 'done');
    assert.deepEqual(w.toPill.at(-1)[2].cmd, { kind: 'compare' });
    await w.fromPill({
      ownerGen: 1,
      state: { selGen: 1, rev: 3, mode: 'pick', engine: 'designer', drewWith: 'instant', action: 'bolder', canCompare: true, comparing: true, pick: { name: 'Hero' }, versions: [{ id: 'instant-1-1', n: 1 }], shownVariantId: 'instant-1-1' },
    });
    assert.equal(w.lastState().comparing, true);
  });

  it('relays extension-initiated Keep, Apply and Remove under active ownership and refuses stale or bad hashes', async () => {
    const w = world();
    await serve(w);
    await owned(w, 1);
    const hash = 'a'.repeat(64);
    await w.fromPill({ ownerGen: 1, state: { selGen: 2, rev: 1, mode: 'pick', engine: 'designer', pick: { name: 'Hero', hash }, versions: [] } });
    const d = await w.fromPill({ ownerGen: 1, draw: { element: { name: 'Hero', html: '<h1>A</h1>', css: '' }, steer: null } });
    assert.equal(d.ok, true);
    await w.say({ type: 'versions', drawId: d.drawId, variants: [{ id: 'v1', n: 1, html: '<h1>B</h1>', css: '' }] });
    // Mismatched drawId or stale selGen is rejected.
    assert.deepEqual(await w.fromPill({ ownerGen: 1, keep: { drawId: 'wrong', variantId: 'v1', selGen: 2 } }), { ok: false, outcome: 'stale' });
    assert.deepEqual(await w.fromPill({ ownerGen: 1, keep: { drawId: d.drawId, variantId: 'v1', selGen: 1 } }), { ok: false, outcome: 'stale' });
    // Matching Designer keep relays directly to Loop and routes keepAck back to the pill.
    const k1 = await w.fromPill({ ownerGen: 1, keep: { drawId: d.drawId, variantId: 'v1', selGen: 2 } });
    assert.equal(k1.ok, true);
    const sentKeep = w.toLoop.filter((m) => m.type === 'keep').at(-1);
    assert.deepEqual([sentKeep.txId, sentKeep.drawId, sentKeep.variantId], [k1.txId, d.drawId, 'v1']);
    await w.say({ type: 'keepAck', txId: k1.txId, outcome: 'applied' });
    assert.deepEqual(w.toPill.at(-1)[2].keepAck, { txId: k1.txId, drawId: d.drawId, outcome: 'applied' });
    // Instant apply & Remove require valid 64-hex hash and matching selGen.
    assert.deepEqual(await w.fromPill({ ownerGen: 1, keep: { op: 'apply', variantId: 'instant-1-1', selGen: 2, hash: 'bad', element: { name: 'Hero', html: '<h1>C</h1>', css: '' }, original: { name: 'Hero', html: '<h1>A</h1>', css: '' } } }), { ok: false, outcome: 'refused' });
    const k2 = await w.fromPill({ ownerGen: 1, keep: { op: 'apply', variantId: 'instant-1-1', selGen: 2, hash, element: { name: 'Hero', html: '<h1>C</h1>', css: '' }, original: { name: 'Hero', html: '<h1>A</h1>', css: '' } } });
    assert.equal(k2.ok, true);
    const sentApply = w.toLoop.filter((m) => m.type === 'keep').at(-1);
    assert.deepEqual([sentApply.op, sentApply.hash, sentApply.variantId], ['apply', hash, 'instant-1-1']);
    await w.say({ type: 'keepAck', txId: k2.txId, outcome: 'applied' });
    assert.deepEqual(w.toPill.at(-1)[2].keepAck, { txId: k2.txId, drawId: null, op: 'apply', selGen: 2, variantId: 'instant-1-1', outcome: 'applied' }, 'apply keepAck carries selGen and variantId');
    const k3 = await w.fromPill({ ownerGen: 1, keep: { op: 'remove', selGen: 2, hash, element: { name: 'Hero', html: '<h1>A</h1>', css: '' } } });
    assert.equal(k3.ok, true);
    const sentRm = w.toLoop.filter((m) => m.type === 'keep').at(-1);
    assert.deepEqual([sentRm.op, sentRm.hash, sentRm.selGen], ['remove', hash, 2]);
  });
});

// The outbound serializer (r2-7, r3-3) on a real page: what leaves for the person's designer.
describe('Live via Loop: what leaves the extension', () => {
  let browser, page;
  before(async () => {
    const { default: puppeteer } = await import('puppeteer');
    browser = await puppeteer.launch({ headless: true });
    page = await browser.newPage();
    await page.setContent('<!doctype html><body></body>');
    await page.addScriptTag({ content: readFileSync(new URL('../extension/account/live/outbound.js', import.meta.url), 'utf8') });
  });
  after(async () => { await browser?.close(); });

  it('keeps the element’s shape and drops what runs, loads or holds a value', async () => {
    const html = await page.evaluate(() => globalThis.ImpeccableLive.outbound.html(`
      <form class="signin" data-state="open" onsubmit="steal()">
        <script>steal()</script><iframe src="https://evil.test/"></iframe><noscript>x</noscript>
        <label for="email">Email</label><input id="email" type="email" value="sam@northwind.test" data-user="u-881">
        <input type="password" id="pw-hunter2" class="secret-hunter2" aria-label="hunter2" value="hunter2-Swordfish">
        <textarea autocomplete="one-time-code" id="otp-482913" aria-label="918273">918273</textarea>
        <div contenteditable data-impeccable-secret-field>swordfish <b>551177</b></div>
        <select><option selected value="pro">Pro</option></select>
        <a href="https://shop.test/cart?session=abc#x" title="${'t'.repeat(300)}">Cart</a><img src="/img/hero.png?token=zzz" alt="Hero" srcset="a.png 2x">
        <div style="color: red; background: url(/img/bg.png?token=inline1)" class="tile">Tile</div>
        <div style="background-image: image-set('/i.png?token=set1' 1x)">x</div>
        <style>@import url("https://evil.test/a.css"); [value="hunter2"] { color: red }</style>
        <link rel="stylesheet" href="https://evil.test/b.css"><base href="https://evil.test/"><meta http-equiv="refresh" content="0;url=https://evil.test/">
        <svg><image href="https://evil.test/i.png?token=svg1"/><symbol id="ring"/><filter id="glow"/><use href="#ring"/><use href="#pw-hunter2"/><rect style="filter: url(#glow)"/></svg>
        <a href="#reset-token-AbCd1234">Reset</a><div><noframes><script>steal()</script></noframes></div>
      </form>`));
    for (const gone of ['steal', 'evil.test', '<script', '<iframe', '<noscript', '<style', '<link', '<base', '<meta', 'sam@northwind', 'u-881', 'hunter2', 'Swordfish', '918273', '482913', 'swordfish', '551177', 'session=abc', 'token=', 'shop.test', 'srcset', 'selected', 'image-set', 'reset-token', 'noframes']) {
      assert.ok(!html.includes(gone), `${gone} left: ${html}`);
    }
    for (const kept of ['class="signin"', 'data-state=""', 'id="email"', '>Email<', 'href="/cart"', 'src="/img/hero.png"', 'alt="Hero"', '>Cart<', 'type="password"', 'type="email"', 'color: red', 'url(&quot;/img/bg.png&quot;)', '<use href="#ring">', 'url(&quot;#glow&quot;)']) {
      assert.ok(html.includes(kept), `${kept} missing: ${html}`);
    }
    assert.ok(!/title="t{201,}"/.test(html), 'values capped at 200');
  });

  // The vectors Loop's own tests hold too (CryptoKit agrees), so the two ends can't drift.
  it('hashes a pick as Loop does: legacy html + newline + css by default, length-prefixed UTF-8 when negotiated', async () => {
    const refV2 = (h, c) => {
      const hb = Buffer.from(h, 'utf8'), cb = Buffer.from(c, 'utf8');
      const hl = Buffer.alloc(8), cl = Buffer.alloc(8);
      hl.writeBigUInt64BE(BigInt(hb.length)); cl.writeBigUInt64BE(BigInt(cb.length));
      return createHash('sha256').update(Buffer.concat([hl, hb, cl, cb])).digest('hex');
    };
    const legacy = await page.evaluate(() => globalThis.ImpeccableLive.outbound.hash({ html: '<button>Café</button>', css: 'button{}' }));
    assert.equal(legacy, 'e3673e91fade9c925e2a8e54d9f68809bfbbd8e7c0013fda80a1c9c2b871356d');
    const got = await page.evaluate(() => globalThis.ImpeccableLive.outbound.hash({ html: '<button>Café</button>', css: 'button{}' }, true));
    assert.equal(got, '16e9351a8948b2ac70606535fb6eadc83e436a2ee6b2f435a6e7625995a30903');
    assert.equal(got, refV2('<button>Café</button>', 'button{}'));
    // Boundary collision pair: identical under legacy html + "\n" + css, distinct with length prefixes.
    const [la, lb, a, b] = await page.evaluate(() => [
      globalThis.ImpeccableLive.outbound.hash({ html: '<div>a</div>\nb{}', css: 'c{}' }),
      globalThis.ImpeccableLive.outbound.hash({ html: '<div>a</div>', css: 'b{}\nc{}' }),
      globalThis.ImpeccableLive.outbound.hash({ html: '<div>a</div>\nb{}', css: 'c{}' }, true),
      globalThis.ImpeccableLive.outbound.hash({ html: '<div>a</div>', css: 'b{}\nc{}' }, true),
    ]);
    assert.equal(la, lb);
    assert.equal(a, '10d5f8b16fe0b8e3097b106ee1895d6002b588fdd7f276e18a67d8973b6fe067');
    assert.equal(b, '5d4d8fa5669459219a6cf8f22423ada37eb40ca619ede4d036abb17c7d545bf1');
    assert.notEqual(a, b);
    const big = 'x'.repeat(256 * 1024);
    assert.equal(await page.evaluate((h) => globalThis.ImpeccableLive.outbound.hash({ html: h, css: 'é' }), big), createHash('sha256').update(`${big}\né`).digest('hex'));
    assert.equal(await page.evaluate((h) => globalThis.ImpeccableLive.outbound.hash({ html: h, css: 'é' }, true), big), refV2(big, 'é'));
  });

  it('keeps CSS that styles, minus attribute-value tests and URL queries', async () => {
    const css = await page.evaluate(() => globalThis.ImpeccableLive.outbound.css(`
      @import url("https://evil.test/x.css");
      .hero { background: url("https://cdn.test/bg.png?sig=123#f"); color: rgb(20, 20, 20); }
      input[value="hunter2"] { outline: red; }
      [data-user="u-881"] .name, .name { font-weight: 600; }
      .icon { background-image: url("data:image/png;base64,${'A'.repeat(100)}"); }
      .big { background-image: url("data:image/png;base64,${'A'.repeat(9000)}"); }
      .js { background: url("javascript:alert(1)"); }
      @media (max-width: 600px) { .hero { padding: 8px; } }
      @layer utilities { .p-4 { padding: 16px; } }`));
    for (const gone of ['evil.test', 'sig=123', '#f', 'hunter2', 'u-881', 'javascript']) assert.ok(!css.includes(gone), `${gone} left: ${css}`);
    for (const kept of ['https://cdn.test/bg.png', 'color: rgb(20, 20, 20)', '.name { font-weight: 600; }', 'data:image/png;base64,AAAA', '@media (max-width: 600px)', '@layer utilities { .p-4 { padding-top: 16px']) assert.ok(css.includes(kept), `${kept} missing: ${css}`);
    assert.ok(!css.includes('A'.repeat(9000)), 'a data: image past 8 KB is dropped');
  });

  it('drops CSS that names a secret field in the element, and treats a pick inside one as secret', async () => {
    const out = await page.evaluate(() => globalThis.ImpeccableLive.outbound.element(
      '<div class="row"><input type="password" id="pw-hunter2" class="secret-hunter2"><span class="hint">Hint</span></div>',
      '#pw-hunter2 { border: 1px solid; }\n.secret-hunter2:focus { outline: 0; }\n.hint { color: gray; }\n.row .secret-hunter2-x { color: blue; }'));
    assert.ok(!out.css.includes('hunter2 {') && !out.css.includes('.secret-hunter2:'), out.css);
    assert.ok(out.css.includes('.hint { color: gray; }') && out.css.includes('.secret-hunter2-x'), `a longer class isn't the secret's: ${out.css}`);
    const inside = await page.evaluate(() => globalThis.ImpeccableLive.outbound.element('<b class="code-551177" aria-label="918273">918273</b>', '', { secret: true }));
    assert.equal(inside.html, '<b></b>');
  });

  it('drops CSS naming a secret field however it is written, and keeps the rest of the list whole', async () => {
    const out = await page.evaluate(() => globalThis.ImpeccableLive.outbound.element(
      '<div class="row"><input type="password" id="pw:hunter2"><div data-impeccable-secret-field id="otp-551177"><b class="code-9">1</b></div><span class="safe">ok</span></div>',
      '#pw\\:hunter2 { color: red; }\n#otp-551177 b { color: red; }\n.code-9 { color: red; }\n:is(.safe, .code-9) { color: red; }\n.safe, .row { color: green; }\n.code-90 { color: blue; }',
      { hidden: new Set(['#around-77']) }));
    for (const gone of ['hunter2', '551177', '.code-9 ', ':is(']) assert.ok(!out.css.includes(gone), `${gone} left: ${out.css}`);
    const conditions = await page.evaluate(() => globalThis.ImpeccableLive.outbound.css('@supports selector(#pw-hunter2) { .safe { color: red; } }\n@supports (background-image: url("/i.png?token=s1")) { .safe { color: red; } }\n@media (max-width: 600px) { .safe { color: blue; } }'));
    assert.equal(conditions, '@media (max-width: 600px) { .safe { color: blue; } }', 'conditions that name or load go');
    assert.ok(out.css.includes('.safe, .row { color: green; }'), out.css);
    assert.ok(out.css.includes('.code-90'), `a longer class isn't the secret's: ${out.css}`);
    const around = await page.evaluate(() => globalThis.ImpeccableLive.outbound.element('<b>x</b>', '#around-77 b { color: red; }\nb { color: blue; }', { secret: true, hidden: new Set(['#around-77']) }));
    assert.equal(around.css, 'b { color: blue; }', 'a secret ancestor of the pick, named in CSS');
  });
});

// The worker and the pill together: the real loop.js on a stubbed Chrome, the real pill in a real page, every message
// between them crossing as Chrome would carry it. Loop's line stands in for the bar only while owned, and what the
// designer gets is serialized first.
describe('Live via Loop: the worker and the pill together', () => {
  let browser, page, w;
  const src = (f) => readFileSync(new URL(`../extension/account/live/${f}.js`, import.meta.url), 'utf8');
  const direct = (liveLoop) => page.evaluate((x) => window.__fromWorker(x), liveLoop);
  const barHidden = () => page.evaluate(() => ImpeccableLive.pill.root().querySelector('.pa').hidden);
  const gbarVisible = () => page.evaluate(() => !ImpeccableLive.pill.root().querySelector('.gbar').hidden);
  const isBlurred = () => page.evaluate(() => ImpeccableLive.pill.root().querySelector('.ui').classList.contains('blurred'));
  const clickShadow = async (selector) => (await page.evaluateHandle((sel) => ImpeccableLive.pill.root().querySelector(sel), selector)).asElement().click();
  const shown = () => page.evaluate(() => document.querySelector('[data-live-variant] h1')?.textContent ?? null);
  const replies = [];
  before(async () => {
    const { default: puppeteer } = await import('puppeteer');
    browser = await puppeteer.launch({ headless: true });
    page = await browser.newPage();
    await page.setViewport({ width: 1024, height: 700 });
    await page.setContent(`<!doctype html><body style="margin:0;font:16px sans-serif">
      <section id="hero" class="hero" style="margin:80px;padding:24px;width:420px;background:#eee">
        <h1>Plans</h1><input type="password" value="hunter2-Swordfish"><a href="/buy?ref=abc">Buy</a></section>
      <input id="pw" type="password" aria-label="hunter2" style="margin:0 80px;width:200px;height:40px"></body>`);
    w = world();
    // The pill's sendMessage reaches the worker's listener, from tab 7's document on localhost.
    await page.exposeFunction('__toWorker', (liveLoop) => w.fromPill(liveLoop));
    await page.evaluate(() => {
      let listener = null;
      window.chrome = { runtime: { id: 'ext', onMessage: { addListener(f) { listener = f; } }, sendMessage: (m) => window.__toWorker(m.liveLoop) } };
      window.__fromWorker = (liveLoop) => new Promise((resolve) => listener({ liveLoop }, { id: 'ext' }, resolve));
    });
    await page.addScriptTag({ content: ['sanitize', 'edits', 'capture', 'render', 'outbound', 'pill'].map(src).join('\n') });
    // The worker's tabs.sendMessage reaches the pill's listener.
    w.pill.answer = async (m) => { const r = await direct(m); replies.push([m, r]); return r; };
    await serve(w);
  });
  after(async () => { await browser?.close(); });

  it('starts Loop ownership in browse mode with the compact bar, dims across blur/refocus, and runs pick, actions, versions and Keep end to end', async () => {
    await welcomed(w);
    assert.deepEqual(w.lastState().pick, undefined, 'the open pill said nothing is picked');
    assert.equal(await barHidden(), true, 'picking: no contextual bar before pick');
    await w.say({ type: 'own', ownerGen: 1, rev: w.lastState().rev });
    await tick(50);
    assert.equal(w.lastState().mode, 'browse', 'Loop takes over in browse mode, never auto-picking');
    assert.equal(await gbarVisible(), true, 'global bottom capsule is shown in Browse mode');
    assert.equal(await barHidden(), true, 'contextual bar stays hidden in Browse mode');
    // Quick theme toggle flips light/dark on the bar without disturbing Browse mode.
    await clickShadow('.gbar [data-a="theme"]');
    await tick(30);
    const flipped = await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.ui').getAttribute('data-bar-theme'));
    assert.ok(flipped === 'light' || flipped === 'dark', `theme toggle set ${flipped}`);
    await clickShadow('.gbar [data-a="theme"]');
    await tick(30);
    const backTheme = await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.ui').getAttribute('data-bar-theme'));
    assert.equal(backTheme, flipped === 'dark' ? 'light' : 'dark');
    // In browse mode, hover outlines nothing, clicks reach the page, and Escape passes through.
    await page.evaluate(() => {
      window.__pageClicks = 0; window.__pageEsc = 0;
      document.querySelector('#hero').addEventListener('click', () => { window.__pageClicks++; });
      window.addEventListener('keydown', (e) => { if (e.key === 'Escape') window.__pageEsc++; });
    });
    const box = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(box.x + 10, box.y + 10);
    await page.mouse.click(box.x + 10, box.y + 10);
    await page.keyboard.press('Escape');
    await tick(50);
    assert.deepEqual(await page.evaluate(() => [window.__pageClicks, window.__pageEsc, ImpeccableLive.pill.root().querySelector('.ring').hidden]), [1, 1, true]);
    assert.equal(w.lastState().pick, undefined, 'clicks in browse mode never pick');
    const cmd = (kind, over = {}, gen = 1) => w.say({ type: 'cmd', cmdId: `c-${Math.random()}`, ownerGen: gen, docId: 'doc-7', selGen: w.lastState().selGen, rev: w.lastState().rev, kind, ...over });
    // Enter pick mode from the in-extension bottom capsule.
    await clickShadow('.gbar [data-mode="pick"]');
    await tick(50);
    assert.equal(w.lastState().mode, 'pick');
    await page.mouse.move(box.x + 10, box.y + 10);
    await page.mouse.click(box.x + 10, box.y + 10);
    await tick(50);
    assert.equal(await barHidden(), false, 'compact contextual ask bar opens for the pick');
    assert.equal(await page.evaluate(() => window.__pageClicks), 1, 'pick mode intercepts clicks');
    assert.deepEqual([w.lastState().selGen, w.lastState().pick.name], [2, 'Hero']);
    assert.equal(w.toLoop.filter((m) => m.type === 'draw').length, 0, 'picking opens Ask bar without burning a premature draw');
    // Open 3x3 action popover, choose Bolder, and submit with the gold Go key.
    await clickShadow('.pa [data-a="actions"]');
    await tick(30);
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelectorAll('.act-pop [data-act]').length), 9, 'all 9 sub-commands in popover');
    await clickShadow('.act-pop [data-act="bolder"]');
    await tick(30);
    await clickShadow('.pa [data-a="go"]');
    await tick(50);
    // What leaves is serialized, secret-stripped, and carries the chosen sub-command.
    const draw = w.toLoop.filter((m) => m.type === 'draw').at(-1);
    assert.equal(draw.action, 'bolder');
    assert.equal(draw.steer, '/bolder');
    assert.ok(draw.element.html.includes('<h1>Plans</h1>') && !draw.element.html.includes('hunter2') && !draw.element.html.includes('ref=abc'), draw.element.html);
    assert.equal(w.lastState().drawing?.drawId, draw.drawId, 'Loop hears the draw');
    await w.say({ type: 'versions', drawId: draw.drawId, variants: [{ id: 'v1', n: 1, html: '<section class="hero"><h1>One</h1><script>window.ran=1</script></section>', css: '' }, { id: 'v2', n: 2, html: '<section class="hero"><h1>Two</h1></section>', css: 'body { display: none } .hero h1 { color: teal }' }] });
    await tick(50);
    assert.equal(await shown(), 'One');
    assert.equal(await page.evaluate(() => window.ran), undefined, 'rendered through the sanitizer');
    assert.deepEqual(w.lastState().versions, [{ id: 'v1', n: 1 }, { id: 'v2', n: 2, dropped: 1 }]);
    assert.equal(w.lastState().drawing, undefined, 'the draw is done: Loop leaves working');
    await clickShadow('.pa [data-v="2"]');
    await tick(50);
    assert.equal(await shown(), 'Two');
    assert.equal(w.lastState().shownVariantId, 'v2');
    // Blur and refocus: controls stay in place dimmed and inert (focus leaves the bar), landed Version 2 survives, and Keep still works after refocus.
    await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.pa [data-a="keep"]')?.focus());
    w.win.focused = false;
    await w.focusTo(-1);
    await tick(50);
    assert.equal(await isBlurred(), true, 'blur dims controls in place');
    assert.deepEqual(await page.evaluate(() => {
      const r = ImpeccableLive.pill.root();
      return [r.querySelector('.gbar').inert, r.querySelector('.pa').inert, r.activeElement === null];
    }), [true, true, true], 'paused controls are inert and release keyboard focus');
    assert.equal(await shown(), 'Two', 'landed version stays on page across blur');
    w.win.focused = true;
    await w.focusTo(1);
    await tick(50);
    assert.deepEqual([w.lastState().mode, w.lastState().pick?.name, w.lastState().shownVariantId, w.lastState().versions.length], ['pick', 'Hero', 'v2', 2]);
    await w.say({ type: 'own', ownerGen: 11, rev: w.lastState().rev });
    await tick(50);
    assert.equal(await isBlurred(), false, 'refocus restores active controls');
    assert.equal(await shown(), 'Two');
    assert.deepEqual([w.lastState().ownerGen, w.lastState().shownVariantId, w.lastState().versions.length], [11, 'v2', 2]);
    await cmd('steer', { text: 'warmer', selGen: 0 }, 11);
    assert.equal(w.toLoop.filter((m) => m.type === 'ack').at(-1).outcome, 'stale', 'an older pick');
    // Clicking Keep right in the compact bar sends the keep transaction directly to Loop.
    await clickShadow('.pa [data-a="keep"]');
    await tick(50);
    const keep = w.toLoop.filter((m) => m.type === 'keep');
    assert.deepEqual(keep.map((k) => [k.drawId, k.variantId]), [[draw.drawId, 'v2']]);
    await w.say({ type: 'keepAck', txId: keep[0].txId, outcome: 'applied' });
    await tick(50);
    assert.deepEqual(replies.filter(([m]) => m.keepAck).map(([, r]) => r), [{}], 'the pill took the ack');
    // Escape ladder: ready -> discard (asking) -> drop pick (picking) -> browse -> passes through to page.
    await page.keyboard.press('Escape');
    await tick(50);
    assert.equal(await shown(), null, 'first Esc discards versions');
    assert.equal(w.lastState().pick?.name, 'Hero');
    await page.keyboard.press('Escape');
    await tick(50);
    assert.deepEqual([w.lastState().mode, w.lastState().pick], ['pick', undefined], 'second Esc drops pick');
    await page.keyboard.press('Escape');
    await tick(50);
    assert.equal(w.lastState().mode, 'browse', 'third Esc returns to browse instead of closing ownership');
    await page.keyboard.press('Escape');
    await tick(50);
    assert.equal(await page.evaluate(() => window.__pageEsc), 2, 'fourth Esc in browse passes through to page');
    // Loop stops showing (lease lapse): bar dims cleanly in place, stale commands refused.
    w.clock.pass(LEASE_MS + 100);
    await tick(700);
    assert.equal(await isBlurred(), true, 'lease lapse dims controls in place');
  });

  it('takes a note’s picture for Loop to read in chunks, and removes an element as a Keep of its own', async () => {
    await w.say({ type: 'own', ownerGen: 2, rev: w.lastState().rev });
    await tick(50);
    const cmd = (kind, over = {}) => w.say({ type: 'cmd', cmdId: `c-${Math.random()}`, ownerGen: 2, docId: 'doc-7', selGen: w.lastState().selGen, rev: w.lastState().rev, kind, ...over });
    const ack = () => w.toLoop.filter((m) => m.type === 'ack').at(-1).outcome;
    const draws = () => w.toLoop.filter((m) => m.type === 'draw').length;
    const box = await (await page.$('#hero')).boundingBox();
    const pickHero = async () => { await page.mouse.move(box.x + 10, box.y + 10); await page.mouse.click(box.x + 10, box.y + 10); await tick(100); };
    await cmd('mode', { mode: 'note' });
    await tick(50);
    assert.deepEqual([ack(), w.lastState().mode, w.lastState().noteOn], ['done', 'note', false], 'no note yet is false, never null');
    const before = draws();
    await pickHero();
    assert.equal(draws(), before, 'a note only picks: no draw');
    const noteOn = w.lastState().noteOn;
    assert.deepEqual([noteOn.name, noteOn.picture.state, noteOn.picture.bytes, noteOn.picture.w, noteOn.picture.h], ['Hero', 'ready', 600, 30, 20]);
    assert.deepEqual(w.crops.at(-1).slice(1), [noteOn.rect, { x: 0, y: 0, w: 1024, h: 700 }], 'cropped to the pick on the screen it was measured on');
    assert.equal(noteOn.picture.sha256, createHash('sha256').update(Uint8Array.from({ length: 600 }, (_, i) => i % 256)).digest('hex'));
    await cmd('noteRead', { noteId: noteOn.noteId, captureId: noteOn.captureId, offset: 0, length: 512 });
    const chunk = w.toLoop.at(-1);
    assert.deepEqual([chunk.type, chunk.offset, chunk.total, chunk.sha256, Buffer.from(chunk.data, 'base64').length], ['noteChunk', 0, 600, noteOn.picture.sha256, 512]);
    await cmd('noteRead', { noteId: noteOn.noteId, captureId: 'an-older-capture', offset: 0, length: 512 });
    assert.equal(ack(), 'stale');
    await cmd('transferred', { noteId: noteOn.noteId });
    assert.equal(w.lastState().noteOn, false, 'sent: the picture is let go, as false (Loop reads a Bool)');
    // Remove: the click picks, Loop's Delete removes, and the element is dashed until the designer answers.
    await cmd('mode', { mode: 'remove' });
    await tick(50);
    await pickHero();
    assert.equal(draws(), before, 'a removal only picks');
    await cmd('remove');
    await tick(50);
    const keep = w.toLoop.filter((m) => m.type === 'keep').at(-1);
    assert.deepEqual([keep.op, keep.drawId, keep.variantId], ['remove', null, null]);
    assert.ok(keep.element.html.includes('<h1>Plans</h1>') && !keep.element.html.includes('hunter2'), keep.element.html);
    const hero = () => page.evaluate(() => [ImpeccableLive.pill.root().querySelector('.ring').classList.contains('rm'), getComputedStyle(document.querySelector('#hero')).display]);
    assert.deepEqual(await hero(), [true, 'block']);
    // An answer carrying another pick's selection hides nothing.
    await direct({ ownerGen: 2, keepAck: { op: 'remove', selGen: w.lastState().selGen - 1, outcome: 'sent' } });
    assert.deepEqual(await hero(), [true, 'block']);
    await w.say({ type: 'keepAck', txId: keep.txId, outcome: 'sent' });
    await tick(50);
    assert.deepEqual(await hero(), [false, 'none'], 'sent: it collapses');
    await page.evaluate(() => document.querySelector('#hero').style.removeProperty('display'));
    // Insert: a click in the anchor's top quarter picks it with the live placement rail, and Create asks for a new element there.
    await cmd('mode', { mode: 'insert' });
    await tick(50);
    await pickHero();
    assert.equal(w.lastState().pick.place, 'before');
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.ins-rail').hidden), false, 'insert rail shown');
    await clickShadow('.pa [data-a="go"]');
    await tick(50);
    assert.deepEqual(w.toLoop.filter((m) => m.type === 'draw').at(-1).insert, { place: 'before' });
    // Its versions are new elements beside the anchor, which stays.
    const insertDraw = w.toLoop.filter((m) => m.type === 'draw').at(-1);
    await w.say({ type: 'versions', drawId: insertDraw.drawId, variants: [{ id: 'n1', n: 1, html: '<p class="note">New</p>', css: '' }] });
    await tick(50);
    const where = () => page.evaluate(() => { const v = document.querySelector('[data-live-variant]'); const hero = document.querySelector('#hero'); return [v?.nextElementSibling === hero, hero.contains(v), getComputedStyle(hero).display]; });
    assert.deepEqual(await where(), [true, false, 'block']);
    await cmd('place', { place: 'inside' });
    await tick(50);
    assert.deepEqual([ack(), w.lastState().pick.place], ['done', 'inside']);
    assert.deepEqual(await where(), [false, true, 'block'], 'moved inside, the anchor still there');
    w.clock.pass(LEASE_MS + 100);
    await tick(700);
  });

  it('offers a pick’s removal on Delete, never from a field, and sends it only on Loop’s confirm (REN-3145)', async () => {
    await w.say({ type: 'own', ownerGen: 9, rev: w.lastState().rev });
    await tick(50);
    const cmd = (kind, over = {}) => w.say({ type: 'cmd', cmdId: `c-${Math.random()}`, ownerGen: 9, docId: 'doc-7', selGen: w.lastState().selGen, rev: w.lastState().rev, kind, ...over });
    const keeps = () => w.toLoop.filter((m) => m.type === 'keep').length;
    await cmd('mode', { mode: 'pick' });
    await tick(50);
    const box = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(box.x + 10, box.y + 10);
    await page.mouse.click(box.x + 10, box.y + 10);
    await tick(50);
    const picked = w.lastState().selGen;
    const before = keeps();
    const now = () => [w.lastState().mode, w.lastState().pick?.name, w.lastState().selGen];
    // Backspace inside the Ask bar's own input never offers removal.
    await page.keyboard.press('Backspace');
    await tick(30);
    assert.deepEqual([...now(), keeps()], ['pick', 'Hero', picked, before]);
    // Once focus leaves the input, Delete offers the removal: remove mode, the same pick, and nothing sent.
    await page.evaluate(() => ImpeccableLive.pill.root().activeElement?.blur());
    await page.keyboard.press('Delete');
    await tick(50);
    assert.deepEqual([...now(), keeps()], ['remove', 'Hero', picked, before]);
    // Esc takes the offer back to the pick.
    await page.keyboard.press('Escape');
    await tick(50);
    assert.deepEqual(now(), ['pick', 'Hero', picked]);
    // A key typed in one of the page's fields is the field's.
    await page.focus('#pw');
    await page.keyboard.press('Backspace');
    await tick(50);
    assert.deepEqual(now(), ['pick', 'Hero', picked]);
    await page.evaluate(() => document.activeElement.blur());
    // So is one in a web component's own shadow root, open or closed.
    await page.evaluate(() => {
      for (const [tag, mode] of [['x-open-field', 'open'], ['x-sealed-field', 'closed']]) {
        customElements.define(tag, class extends HTMLElement { constructor() { super(); this.attachShadow({ mode, delegatesFocus: true }).innerHTML = '<input>'; } });
        document.body.append(document.createElement(tag));
      }
    });
    for (const tag of ['x-open-field', 'x-sealed-field']) {
      await page.evaluate((t) => document.querySelector(t).focus(), tag);
      await page.keyboard.press('Backspace');
      await tick(50);
      assert.deepEqual(now(), ['pick', 'Hero', picked], tag);
    }
    await page.evaluate(() => { document.activeElement.blur(); document.querySelectorAll('x-open-field, x-sealed-field').forEach((el) => el.remove()); });
    await page.keyboard.press('Backspace');
    await tick(50);
    assert.deepEqual(now(), ['remove', 'Hero', picked]);
    // A field the page marks secret after the pick changes what may leave: that press sends nothing, the pick is pinned
    // again with its new bytes, and the next press, for the hash Loop now holds, sends those.
    const before_secret = w.lastState().pick.hash;
    assert.match(before_secret ?? '', /^[0-9a-f]{64}$/, 'the state carries the pick’s hash for Loop to pin');
    await page.evaluate(() => document.querySelector('#hero').setAttribute('data-impeccable-secret-maybe', ''));
    await cmd('remove', { cmdId: 'c-remove-stale' });
    await tick(50);
    const staleAck = w.toLoop.filter((m) => m.type === 'ack' && m.cmdId === 'c-remove-stale').at(-1);
    assert.deepEqual([staleAck?.outcome, keeps()], ['stale', before], 'nothing leaves on bytes Loop didn’t pin');
    // Blur while a removal is pending clears the in-flight state so refocusing can retry Remove instead of getting stale.
    const pressedAt = w.lastState().selGen;
    const pinned = w.lastState().pick.hash;
    assert.notEqual(pinned, before_secret, 'pinned again with the secret field’s bytes');
    await cmd('remove', { cmdId: 'c-remove-blur' });
    await tick(50);
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.ring').classList.contains('rm')), true);
    w.win.focused = false;
    await w.focusTo(-1);
    await tick(50);
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.ring').classList.contains('rm')), false, 'blur clears pending removal ring');
    w.win.focused = true;
    await w.focusTo(1);
    await tick(50);
    await w.say({ type: 'own', ownerGen: 91, rev: w.lastState().rev });
    await tick(50);
    const beforeRetry = keeps();
    await w.say({ type: 'cmd', cmdId: 'c-remove-press', ownerGen: 91, docId: 'doc-7', selGen: w.lastState().selGen, rev: w.lastState().rev, kind: 'remove' });
    await tick(50);
    const keep = w.toLoop.filter((m) => m.type === 'keep').at(-1);
    assert.deepEqual([keeps(), keep.op], [beforeRetry + 1, 'remove']);
    // It names the press it answers, so Loop ties it to that press and no later one, and the bytes it pinned.
    assert.deepEqual([keep.cmdId, keep.docId, keep.selGen, keep.hash], ['c-remove-press', 'doc-7', pressedAt, pinned]);
    assert.equal(createHash('sha256').update(`${keep.element.html}\n${keep.element.css}`).digest('hex'), pinned, 'the element hashes as Loop computes it');
    await w.say({ type: 'keepAck', txId: keep.txId, outcome: 'sent' });
    await tick(50);
    assert.deepEqual([w.lastState().mode, w.lastState().pick, await page.evaluate(() => getComputedStyle(document.querySelector('#hero')).display)], ['pick', undefined, 'none']);
    await page.evaluate(() => { const hero = document.querySelector('#hero'); hero.style.removeProperty('display'); hero.removeAttribute('data-impeccable-secret-maybe'); });
    w.clock.pass(LEASE_MS + 100);
    await tick(700);
  });

  it('draws with Instant when Loop’s line says so, from words spoken while pointing, and sends its kept version for the designer to write', async () => {
    // Instant's engine: answers a snap with nothing, and a draw with two versions, the second a while after the first.
    await page.evaluate(() => {
      window.__asks = [];
      window.__draws = [];
      window.__snapData = null;
      ImpeccableLive.connect = () => {
        const heard = [];
        return { onMessage: { addListener: (f) => heard.push(f) }, onDisconnect: { addListener() {} }, disconnect() {},
          postMessage(m) {
            const say = (x, ms = 5) => setTimeout(() => heard.forEach((f) => f(x)), ms);
            if (m.snap) say({ snap: window.__snapData, snapId: m.snap?.id });
            if (m.draw) {
              window.__asks.push(m.draw.ask);
              window.__draws.push({ action: m.draw.action, ask: m.draw.ask });
              say({ draw: m.draw.id, variant: { index: 0, html: '<section class="hero"><h1>Warm</h1></section>', css: '' } });
              say({ draw: m.draw.id, variant: { index: 1, html: '<section class="hero"><h1>Warmer</h1></section>', css: '' } }, 400);
              say({ draw: m.draw.id, done: true }, 420);
            }
          } };
      };
    });
    await w.say({ type: 'own', ownerGen: 3, rev: w.lastState().rev });
    await tick(50);
    const cmd = (kind, over = {}) => w.say({ type: 'cmd', cmdId: `c-${Math.random()}`, ownerGen: 3, docId: 'doc-7', selGen: w.lastState().selGen, rev: w.lastState().rev, kind, ...over });
    // Even a second pick command advances the selection. Wait for the worker to see it.
    const previousGeneration = w.lastState().selGen;
    await cmd('mode', { mode: 'pick' });
    const deadline = Date.now() + 2000;
    while (w.lastState().selGen === previousGeneration && Date.now() < deadline) {
      await tick();
    }
    assert.ok(w.lastState().selGen > previousGeneration, 'worker received the new pick generation');
    await cmd('engine', { engine: 'instant' });
    await tick(50);
    assert.deepEqual([w.lastState().engine, w.lastState().capabilities.instant, w.lastState().capabilities.voice], ['instant', true, true]);
    const draws = w.toLoop.filter((m) => m.type === 'draw').length;
    // Point and speak (REN-2869): no click; Loop's line sends the words heard while the pointer is on the hero.
    const box = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(box.x + 10, box.y + 10);
    await tick(50);
    assert.equal(w.lastState().pick, undefined, 'pointing alone picks nothing');
    // The page moves the hero out from under a still pointer (a scroll, a layout shift): words then take what is under
    // the pointer as they arrive, here nothing pickable, never the element the pointer last moved over.
    await page.evaluate(() => { document.getElementById('hero').style.marginTop = '400px'; });
    await cmd('steer', { text: 'cooler' });
    await tick(100);
    assert.deepEqual([w.lastState().pick, await page.evaluate(() => window.__asks)], [undefined, []]);
    await page.evaluate(() => { document.getElementById('hero').style.marginTop = ''; });
    await cmd('steer', { text: 'warmer' });
    await tick(200);
    // The first version is Loop's as it lands, while its line still shows the rest coming (REN-2868).
    assert.deepEqual([w.lastState().versions.length, w.lastState().drawing?.engine], [1, 'instant']);
    await tick(400);
    assert.equal(w.lastState().drawing, undefined, 'the last version is in: Loop leaves working');
    assert.equal(w.toLoop.filter((m) => m.type === 'draw').length, draws, 'nothing goes to the designer to draw');
    assert.deepEqual(await page.evaluate(() => window.__asks), ['warmer']);
    const versions = w.lastState().versions;
    assert.equal(versions.length, 2);
    // Blur and refocus with Instant: engine and landed versions survive, bar dims in place, Keep still applies.
    w.win.focused = false;
    await w.focusTo(-1);
    await tick(50);
    assert.equal(await isBlurred(), true, 'blur dims compact bar during Instant');
    assert.equal(await shown(), 'Warm');
    w.win.focused = true;
    await w.focusTo(1);
    await tick(50);
    assert.deepEqual([w.lastState().engine, w.lastState().versions.length], ['instant', 2]);
    await w.say({ type: 'own', ownerGen: 31, rev: w.lastState().rev });
    await tick(50);
    const cmd31 = (kind, over = {}) => w.say({ type: 'cmd', cmdId: `c-${Math.random()}`, ownerGen: 31, docId: 'doc-7', selGen: w.lastState().selGen, rev: w.lastState().rev, kind, ...over });
    const pressedAt = w.lastState().selGen;
    const pinned = w.lastState().pick.hash;
    assert.match(pinned ?? '', /^[0-9a-f]{64}$/);
    await cmd31('keep', { variantId: versions[1].id, cmdId: 'c-apply-press' });
    await tick(50);
    const keep = w.toLoop.filter((m) => m.type === 'keep').at(-1);
    assert.deepEqual([keep.op, keep.drawId, keep.variantId], ['apply', null, versions[1].id]);
    assert.deepEqual([keep.cmdId, keep.docId, keep.selGen, keep.hash], ['c-apply-press', 'doc-7', pressedAt, pinned]);
    assert.equal(createHash('sha256').update(`${keep.original.html}\n${keep.original.css}`).digest('hex'), pinned, 'the original hashes as Loop computes it');
    assert.ok(keep.element.html.includes('Warmer'), keep.element.html);
    // The element it replaces, as it was, so the agent can find it in the source.
    assert.ok(keep.original.html && !keep.original.html.includes('Warmer'), keep.original.html);
    assert.equal(keep.original.name, keep.element.name);
    await w.say({ type: 'keepAck', txId: keep.txId, outcome: 'applied' });
    await tick(50);
    assert.deepEqual(replies.filter(([m]) => m.keepAck?.op === 'apply').map(([m]) => m.keepAck.outcome), ['applied'], 'the pill hears it applied');
    // Sub-commands, honest drewWith attribution, and Compare toggle work end to end on both engines.
    await page.evaluate(() => {
      window.__draws = [];
      window.__snapData = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=';
    });
    await cmd31('steer', { text: '', action: 'bolder' });
    await tick(500);
    assert.deepEqual(await page.evaluate(() => window.__draws), [{ action: 'bolder', ask: '' }]);
    assert.equal(w.lastState().drewWith, 'instant');
    assert.equal(w.lastState().action, 'bolder');
    assert.equal(w.lastState().canCompare, true);
    await cmd31('compare');
    await tick(40);
    assert.equal(w.lastState().comparing, true);
    await cmd31('engine', { engine: 'designer' });
    await tick(40);
    assert.equal(w.lastState().engine, 'designer');
    assert.equal(w.lastState().drewWith, 'instant', 'Instant versions stay attributed to Instant after switching engine');
    await cmd31('steer', { text: '', action: 'polish' });
    await tick(60);
    const designerDraw = w.toLoop.filter((m) => m.type === 'draw').at(-1);
    assert.equal(designerDraw.action, 'polish');
    assert.equal(designerDraw.steer, '/polish');
    assert.equal(w.lastState().drewWith, 'designer');
    assert.equal(w.lastState().action, 'polish');
    // Stale apply keepAck from the prior Instant Keep must not label the newer Designer draw.
    await direct({ ownerGen: 31, keepAck: { txId: 'old-apply', drawId: null, op: 'apply', selGen: w.lastState().selGen, variantId: versions[1].id, outcome: 'refused' } });
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.c-err')), null, 'stale apply keepAck ignored on designer draw');
    // Versions arriving while Compare's snap is in flight wait for snap before mounting, and Steer -> Browse restores the original cleanly.
    await w.say({ type: 'versions', drawId: designerDraw.drawId, variants: [{ id: 'dp1', n: 1, html: '<section class="hero"><h1>Polished</h1></section>', css: '' }] });
    await tick(100);
    assert.equal(await shown(), 'Polished');
    assert.equal(w.lastState().canCompare, true, 'Designer draw captured Compare snap before showing preview');
    await clickShadow('.pa [data-a="steer"]');
    await tick(40);
    // Switching back to Browse after Steer removes the mounted preview and restores the original element.
    await clickShadow('.gbar [data-mode="pick"]');
    await clickShadow('.gbar [data-mode="pick"]');
    await tick(50);
    assert.equal(w.lastState().mode, 'browse');
    assert.equal(await shown(), null, 'leaving Steer into Browse cleans up mounted preview');
    assert.equal(await page.evaluate(() => getComputedStyle(document.querySelector('#hero')).display), 'block', 'original element restored');
    w.clock.pass(LEASE_MS + 100);
    await tick(700);
  });

  it('keeps its own lease clock, and names a secret pick by its tag', async () => {
    // From here the pill's messages are recorded, not sent to the worker.
    await page.evaluate(() => { window.__sent = []; window.chrome.runtime.sendMessage = async (m) => { window.__sent.push(m.liveLoop); return m.liveLoop.draw ? { ok: true, drawId: 'dx' } : { ok: true }; }; });
    await direct({ ownerGen: 31, own: false, reason: 'close' });
    await direct({ ownerGen: 7, own: true, until: 500 });
    const { selGen } = (await direct({ report: true })).state;
    assert.deepEqual(await direct({ ownerGen: 7, cmd: { kind: 'mode', mode: 'pick' }, selGen }), { outcome: 'done' });
    assert.deepEqual(await direct({ ownerGen: 7, cmd: { kind: 'letGo' }, selGen: selGen + 1 }), { outcome: 'done' });
    const pw = await (await page.$('#pw')).boundingBox();
    await page.mouse.move(pw.x + 5, pw.y + 5);
    await page.mouse.click(pw.x + 5, pw.y + 5);
    await tick(50);
    await clickShadow('.pa [data-a="go"]');
    await tick(50);
    const sent = await page.evaluate(() => window.__sent);
    assert.equal(sent.filter((m) => m.state).at(-1).state.pick.name, 'input', 'never its aria-label');
    assert.equal(sent.filter((m) => m.draw).at(-1).draw.element.name, 'input');
    // Past its own clock, nothing runs and no renewal brings it back, and the bar stays dimmed.
    await new Promise((resolve) => setTimeout(resolve, 700));
    assert.deepEqual(await direct({ ownerGen: 7, renew: true, until: 3000 }), { ok: false, outcome: 'refused' });
    assert.deepEqual(await direct({ ownerGen: 7, cmd: { kind: 'letGo' }, selGen: 2 }), { ok: false, outcome: 'refused' });
    assert.equal(await isBlurred(), true);
    // Hard teardown restores DOM and unmounts cleanly (still never unhiding the standalone bar).
    await direct({ ownerGen: 7, own: false, reason: 'close' });
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root()), null, 'hard close unmounts host');
    // A pick made in standalone mode before Loop owns the tab is pinned once Loop takes over.
    await page.evaluate(() => ImpeccableLive.pill.start());
    const hero = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(hero.x + 10, hero.y + 10);
    await page.mouse.click(hero.x + 10, hero.y + 10);
    await tick(50);
    await direct({ ownerGen: 70, own: true, until: 60_000 });
    const state = (await direct({ report: true })).state;
    assert.deepEqual([state.pick?.name, /^[0-9a-f]{64}$/.test(state.pick?.hash ?? '')], ['Hero', true]);
  });

  it('ends Loop’s ownership when the pill closes', async () => {
    await direct({ ownerGen: 8, own: true, until: 60_000 });
    await page.evaluate(() => { window.__sent = []; ImpeccableLive.pill.close(); });
    await tick(50);
    assert.deepEqual((await page.evaluate(() => window.__sent)).filter((m) => m.closed), [{ ownerGen: 8, closed: true }]);
    assert.deepEqual(await direct({ ownerGen: 8, cmd: { kind: 'letGo' }, selGen: 2 }), { ok: false, outcome: 'refused' });
  });

  it('keeps every name in the secret field around the pick out of what leaves', async () => {
    await page.evaluate(() => {
      document.body.insertAdjacentHTML('beforeend', '<style>#otp-551177 b { color: red; } b.pickme { font-weight: 700; }</style><div data-impeccable-secret-field id="otp-wrap" style="margin:0 80px"><div id="otp-551177"><b class="pickme" style="display:block;width:120px;height:30px">x</b></div></div>');
      window.__sent = [];
      window.chrome.runtime.sendMessage = async (m) => { window.__sent.push(m.liveLoop); return m.liveLoop.draw ? { ok: true, drawId: 'dy' } : { ok: true }; };
    });
    await direct({ ownerGen: 9, own: true, until: 60_000 });
    const { selGen } = (await direct({ report: true })).state;
    await direct({ ownerGen: 9, cmd: { kind: 'mode', mode: 'pick' }, selGen });
    const b = await (await page.$('b.pickme')).boundingBox();
    await page.mouse.move(b.x + 5, b.y + 5);
    await page.mouse.click(b.x + 5, b.y + 5);
    await tick(50);
    await clickShadow('.pa [data-a="go"]');
    await tick(50);
    const draw = (await page.evaluate(() => window.__sent)).filter((m) => m.draw).at(-1).draw;
    assert.ok(!draw.element.css.includes('551177') && !draw.element.css.includes('otp-wrap'), draw.element.css);
    assert.equal(draw.element.name, 'b');
  });

  it('pins and removes with length-prefixed pick hashes under hashV2, and rehashes a preserved pick when format changes', async () => {
    const refV2 = (h, c) => {
      const hb = Buffer.from(h, 'utf8'), cb = Buffer.from(c, 'utf8');
      const hl = Buffer.alloc(8), cl = Buffer.alloc(8);
      hl.writeBigUInt64BE(BigInt(hb.length)); cl.writeBigUInt64BE(BigInt(cb.length));
      return createHash('sha256').update(Buffer.concat([hl, hb, cl, cb])).digest('hex');
    };
    await direct({ ownerGen: 9, own: false, reason: 'close' });
    // 1. Legacy ownership: pick #hero in remove mode and confirm reported + removed hashes match legacy html + "\n" + css.
    await direct({ ownerGen: 95, own: true, until: 60_000 });
    const s0 = (await direct({ report: true })).state;
    await direct({ ownerGen: 95, cmd: { kind: 'mode', mode: 'remove' }, selGen: s0.selGen });
    const hero = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(hero.x + 10, hero.y + 10);
    await page.mouse.click(hero.x + 10, hero.y + 10);
    await tick(50);
    const legacyState = (await direct({ report: true })).state;
    assert.equal(legacyState.pick?.name, 'Hero');
    const legacyRes = await direct({ ownerGen: 95, cmd: { kind: 'remove' }, selGen: legacyState.selGen });
    assert.equal(legacyRes.outcome, 'done');
    assert.equal(legacyRes.hash, legacyState.pick.hash);
    assert.equal(createHash('sha256').update(`${legacyRes.element.html}\n${legacyRes.element.css}`).digest('hex'), legacyState.pick.hash);
    // 2. Blur pauses (clearing pending removal) and re-owning with hashV2: true rehashes the preserved pick to length-prefixed v2.
    await direct({ ownerGen: 95, own: false, reason: 'blur' });
    await direct({ ownerGen: 96, own: true, until: 60_000, hashV2: true });
    const v2State = (await direct({ report: true })).state;
    const expectedV2 = refV2(legacyRes.element.html, legacyRes.element.css);
    assert.equal(v2State.pick?.hash, expectedV2, 'preserved pick is rehashed to v2 on hashV2 ownership');
    assert.notEqual(v2State.pick?.hash, legacyState.pick.hash);
    // 3. Remove under hashV2 reports the length-prefixed v2 hash matching its element bytes.
    const v2Res = await direct({ ownerGen: 96, cmd: { kind: 'remove' }, selGen: v2State.selGen });
    assert.equal(v2Res.outcome, 'done');
    assert.equal(v2Res.hash, expectedV2);
    assert.equal(refV2(v2Res.element.html, v2Res.element.css), v2Res.hash);
    // 4. Switching back to legacy ownership rehashes the preserved pick back to legacy.
    await direct({ ownerGen: 96, own: false, reason: 'blur' });
    await direct({ ownerGen: 97, own: true, until: 60_000 });
    const backState = (await direct({ report: true })).state;
    assert.equal(backState.pick?.hash, legacyState.pick.hash, 'preserved pick rehashes back to legacy when hashV2 is absent');
    await direct({ ownerGen: 97, own: false, reason: 'close' });
  });

  it('checks a pick once it settles, numbers its misses, says what wasn’t checked, and never shows a stale or partial run as clean', async () => {
    await page.evaluate(() => {
      window.__sent = [];
      window.__check = [];
      window.chrome.runtime.sendMessage = async (m) => {
        window.__sent.push(m.liveLoop);
        if (m.liveLoop.check) return window.__check.shift() ?? { ok: true, rows: [], checked: ['design', 'alignment', 'optical'], missed: [] };
        return m.liveLoop.draw ? { ok: true, drawId: 'dc' } : { ok: true };
      };
      window.__check.push({ ok: true, checked: ['alignment', 'optical'], missed: ['design'], rows: [
        { n: 1, kind: 'alignment', what: 'Top edge is off', fix: '6px ↓', where: '#hero > h1', box: { x: 104, y: 104, w: 300, h: 40 } }] });
    });
    await direct({ ownerGen: 10, own: true, until: 60_000 });
    const s0 = (await direct({ report: true })).state;
    await direct({ ownerGen: 10, cmd: { kind: 'mode', mode: 'pick' }, selGen: s0.selGen });
    const hero = await (await page.$('#hero')).boundingBox();
    const ui = (sel) => page.evaluate((s) => [...ImpeccableLive.pill.root().querySelectorAll(s)].filter((e) => !e.closest('[hidden]') && !e.hidden).map((e) => e.textContent.replace(/\s+/g, ' ').trim()), sel);
    // Two quick picks check only the last.
    await page.mouse.move(hero.x + 10, hero.y + 10);
    await page.mouse.click(hero.x + 10, hero.y + 10);
    await page.mouse.click(hero.x + 10, hero.y + 10);
    await tick(450);
    const checks = (await page.evaluate(() => window.__sent)).filter((m) => m.check);
    assert.deepEqual(checks, [{ ownerGen: 10, check: { selector: '#hero' } }]);
    assert.deepEqual(await ui('.chk'), ['Check1']);
    const cells = () => page.evaluate(() => [...ImpeccableLive.pill.root().querySelectorAll('.checks .row')].map((r) => [...r.children].map((c) => c.textContent.trim()).filter(Boolean).join(' ')));
    assert.deepEqual(await cells(), ['1 Top edge is off 6px ↓ Alignment', 'Optical fine', 'Design wasn’t checked']);
    assert.deepEqual(await ui('.mn'), ['1'], 'the miss is numbered on its part');
    assert.ok((await page.evaluate(() => window.__sent)).filter((m) => m.state).every((m) => !JSON.stringify(m.state).includes('Top edge')), 'rows stay in the page');
    // A press that the page made up (isTrusted false) does nothing; the person's own does.
    await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.chk').click());
    await tick(20);
    assert.equal((await page.evaluate(() => window.__sent)).filter((m) => m.check).length, 1);
    const key = await page.evaluate(() => { const r = ImpeccableLive.pill.root().querySelector('.chk').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
    await page.evaluate(() => window.__check.push({ ok: false, why: 'timeout', checked: [], missed: ['design', 'alignment', 'optical'] }));
    await page.mouse.click(key.x, key.y);
    await tick(20);
    assert.deepEqual(await ui('.checks .say'), ['Check couldn’t finish: the page took too long to measure.']);
    assert.deepEqual(await ui('.checks .foot button'), ['Check again']);
    assert.deepEqual(await ui('.mn'), [], 'no marks from an older run');
    assert.deepEqual(await ui('.chk'), ['Check']);
    // Another check of the tab took over: nothing is said.
    await page.evaluate(() => window.__check.push({ ok: false, why: 'replaced', checked: [], missed: [] }));
    await page.mouse.click(key.x, key.y);
    await tick(20);
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.checks').hidden), true);
    assert.deepEqual(await ui('.chk'), ['Check']);
    await page.evaluate(() => ImpeccableLive.pill.close());
  });

  // Catches (Greptile on #1976) a check answered as the original's after a version that keeps its id was shown while it
  // measured and the original came back before the answer: the worker measured the version through the original's selector.
  it('never takes a check as the original’s when a version showed while it measured, even and back', async () => {
    await page.evaluate(() => {
      window.__sent = [];
      window.__held = new Promise((r) => { window.__release = r; });
      window.chrome.runtime.sendMessage = async (m) => {
        window.__sent.push(m.liveLoop);
        if (m.liveLoop.check) { await window.__held; return { ok: true, rows: [], checked: ['design', 'alignment', 'optical'], missed: [] }; }
        return m.liveLoop.draw ? { ok: true, drawId: 'dh' } : { ok: true };
      };
    });
    await direct({ ownerGen: 13, own: true, until: 60_000 });
    const s0 = (await direct({ report: true })).state;
    await direct({ ownerGen: 13, cmd: { kind: 'mode', mode: 'pick' }, selGen: s0.selGen });
    const hero = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(hero.x + 10, hero.y + 10);
    await page.mouse.click(hero.x + 10, hero.y + 10);
    await tick(450);
    assert.equal((await page.evaluate(() => window.__sent)).filter((m) => m.check).length, 1, 'the check is out, its answer held');
    // Draw and show a version keeping the id, then restore original, all before Check answers.
    await clickShadow('.pa [data-a="go"]');
    await tick(120);
    await direct({ ownerGen: 13, versions: { drawId: 'dh', variants: [{ id: 'v1', n: 1, html: '<section id="hero"><h1>One</h1></section>', css: '' }] } });
    assert.equal(await page.evaluate(() => document.querySelector('[data-live-variant] h1')?.textContent), 'One', 'version mounted on screen before original returned');
    const { selGen } = (await direct({ report: true })).state;
    await direct({ ownerGen: 13, cmd: { kind: 'version', variantId: 'original' }, selGen });
    await page.evaluate(() => window.__release());
    await tick(50);
    const ui = (sel) => page.evaluate((s) => [...ImpeccableLive.pill.root().querySelectorAll(s)].filter((e) => !e.closest('[hidden]') && !e.hidden).map((e) => e.textContent.replace(/\s+/g, ' ').trim()), sel);
    assert.deepEqual(await ui('.checks .say'), ['What’s on view changed while Check measured.']);
    assert.deepEqual(await ui('.chk'), ['Check'], 'no count from a check of the wrong design');
    await page.evaluate(() => ImpeccableLive.pill.close());
  });

  // Catches (Greptile on #1976) a secret field's name reaching the agent through Copy when the check's selector escapes it,
  // and misses past the 60th dropped, so a kind whose misses all came late read as fine.
  it('copies no secret field name however its selector is escaped, and counts every miss', async () => {
    await page.evaluate(() => {
      document.body.insertAdjacentHTML('beforeend', '<div data-impeccable-secret-field id="otp:551177" style="margin:0 80px"><b class="pk2" style="display:block;width:120px;height:30px">x</b></div>');
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t) => { window.__copied = t; } } });
      window.__sent = [];
      const rows = Array.from({ length: 70 }, (_, i) => ({ n: i + 1, kind: i < 64 ? 'alignment' : 'optical', what: `Miss ${i + 1}`, fix: '2px', where: '#otp\\:551177 > b', box: null }));
      window.__check = [{ ok: true, checked: ['alignment', 'optical'], missed: [], rows }];
      window.chrome.runtime.sendMessage = async (m) => {
        window.__sent.push(m.liveLoop);
        if (m.liveLoop.check) return window.__check.shift() ?? { ok: true, rows: [], checked: [], missed: [] };
        return m.liveLoop.draw ? { ok: true, drawId: 'dz' } : { ok: true };
      };
    });
    await direct({ ownerGen: 12, own: true, until: 60_000 });
    const s0 = (await direct({ report: true })).state;
    await direct({ ownerGen: 12, cmd: { kind: 'mode', mode: 'pick' }, selGen: s0.selGen });
    const b = await (await page.$('b.pk2')).boundingBox();
    await page.mouse.move(b.x + 5, b.y + 5);
    await page.mouse.click(b.x + 5, b.y + 5);
    await tick(450);
    const ui = (sel) => page.evaluate((s) => [...ImpeccableLive.pill.root().querySelectorAll(s)].filter((e) => !e.closest('[hidden]') && !e.hidden).map((e) => e.textContent.replace(/\s+/g, ' ').trim()), sel);
    assert.deepEqual(await ui('.chk'), ['Check70'], 'every miss counts');
    assert.ok(!(await ui('.checks .row.still')).some((t) => t.startsWith('Optical')), 'a kind with late misses is not fine');
    const copyKey = await page.evaluateHandle(() => [...ImpeccableLive.pill.root().querySelectorAll('.checks .foot button')].find((x) => x.textContent.trim() === 'Copy'));
    await copyKey.click();
    await tick(50);
    const copied = await page.evaluate(() => window.__copied);
    assert.ok(copied.includes('Miss 70'), 'Copy carries every miss');
    assert.ok(!copied.includes('551177'), copied.slice(0, 300));
    await page.evaluate(() => { ImpeccableLive.pill.close(); document.getElementById('otp:551177').remove(); });
  });

  it('keeps design finding detail in the list, Copy, and Fix, and keeps a dismissed list closed when measuring finishes', async () => {
    await page.evaluate(() => {
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t) => { window.__copied = t; } } });
      window.__sent = [];
      window.__held2 = new Promise((r) => { window.__release2 = r; });
      window.__check = [
        { ok: true, checked: ['design', 'alignment', 'optical'], missed: [], rows: [
          { n: 1, kind: 'design', what: 'Low contrast text', fix: '', detail: '2.8:1 contrast (needs 4.5:1)', where: '#hero > h1', box: null },
        ] },
      ];
      window.chrome.runtime.sendMessage = async (m) => {
        window.__sent.push(m.liveLoop);
        if (m.liveLoop.check) {
          if (window.__holdNext) { window.__holdNext = false; await window.__held2; }
          return window.__check.shift() ?? { ok: true, rows: [], checked: ['design', 'alignment', 'optical'], missed: [] };
        }
        return m.liveLoop.draw ? { ok: true, drawId: 'dd' } : { ok: true };
      };
    });
    await direct({ ownerGen: 14, own: true, until: 60_000 });
    const s0 = (await direct({ report: true })).state;
    await direct({ ownerGen: 14, cmd: { kind: 'mode', mode: 'pick' }, selGen: s0.selGen });
    const hero = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(hero.x + 10, hero.y + 10);
    await page.mouse.click(hero.x + 10, hero.y + 10);
    await tick(450);
    const listText = await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.checks').textContent);
    assert.ok(listText.includes('2.8:1 contrast (needs 4.5:1)'), 'list shows design detail');
    const copyBtn = await page.evaluateHandle(() => [...ImpeccableLive.pill.root().querySelectorAll('.checks .foot button')].find((x) => x.textContent.trim() === 'Copy'));
    await copyBtn.click();
    await tick(40);
    assert.ok((await page.evaluate(() => window.__copied)).includes('2.8:1 contrast (needs 4.5:1)'), 'Copy includes design detail');
    const fixBtn = await page.evaluateHandle(() => [...ImpeccableLive.pill.root().querySelectorAll('.checks .foot button')].find((x) => x.textContent.trim() === 'Fix'));
    await fixBtn.click();
    await tick(40);
    const fixDraw = (await page.evaluate(() => window.__sent)).filter((m) => m.draw).at(-1);
    assert.ok(fixDraw.draw.steer.includes('2.8:1 contrast (needs 4.5:1)'), 'Fix includes design detail');
    // Dismissing while measuring keeps the list closed once Check finishes.
    await page.evaluate(() => { window.__holdNext = true; });
    const chkPos = await page.evaluate(() => { const r = ImpeccableLive.pill.root().querySelector('.chk').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
    await page.mouse.click(chkPos.x, chkPos.y);
    await tick(30);
    const closePos = await page.evaluate(() => { const r = ImpeccableLive.pill.root().querySelector('.checks [data-c="close"]').getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; });
    await page.mouse.click(closePos.x, closePos.y);
    await tick(20);
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.checks').hidden), true);
    await page.evaluate(() => window.__release2());
    await tick(40);
    assert.equal(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.checks').hidden), true, 'dismissed list stays closed after answer lands');
    await page.evaluate(() => ImpeccableLive.pill.close());
  });

  // Catches (Greptile on #2037) a secret descendant's class/id or text leaking through design detail into Copy or Fix
  // when the user picks an ancestor container around a secret field.
  it('omits secret descendant names and details from Copy and Fix while keeping non-secret sibling detail', async () => {
    await page.evaluate(() => {
      document.body.insertAdjacentHTML(
        'beforeend',
        '<section id="wrap-sec" style="margin:0 80px;padding:12px"><p class="ok" style="margin:0">Public copy</p><div data-impeccable-secret-field id="sec-key-77" class="secret-tok-99 calc(100%)" style="height:24px">sk_test</div><span data-impeccable-secret-field id="secret(" style="display:inline-block;width:10px;height:10px"></span></section>',
      );
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async (t) => { window.__copied = t; } } });
      window.__sent = [];
      window.__check = [{
        ok: true,
        checked: ['design'],
        missed: [],
        rows: [
          { n: 1, kind: 'design', what: 'Text overflow', fix: '', detail: 'Overflow in .secret-tok-99 (clipped)', where: '#wrap-sec', box: null },
          { n: 2, kind: 'design', what: 'Clipped text', fix: '', detail: 'sk_test_hidden_value', where: '#sec-key-77', box: null },
          { n: 3, kind: 'design', what: 'Low contrast text', fix: '', detail: '2.9:1 contrast (needs 4.5:1)', where: '#wrap-sec > p.ok', box: null },
        ],
      }];
      window.chrome.runtime.sendMessage = async (m) => {
        window.__sent.push(m.liveLoop);
        if (m.liveLoop.check) return window.__check.shift() ?? { ok: true, rows: [], checked: ['design'], missed: [] };
        return m.liveLoop.draw ? { ok: true, drawId: 'ds' } : { ok: true };
      };
    });
    await direct({ ownerGen: 15, own: true, until: 60_000 });
    const s0 = (await direct({ report: true })).state;
    await direct({ ownerGen: 15, cmd: { kind: 'mode', mode: 'pick' }, selGen: s0.selGen });
    const wrap = await (await page.$('#wrap-sec')).boundingBox();
    await page.mouse.move(wrap.x + 6, wrap.y + 6);
    await page.mouse.click(wrap.x + 6, wrap.y + 6);
    await tick(450);
    const copyBtn = await page.evaluateHandle(() => [...ImpeccableLive.pill.root().querySelectorAll('.checks .foot button')].find((x) => x.textContent.trim() === 'Copy'));
    await copyBtn.click();
    await tick(40);
    const copied = await page.evaluate(() => window.__copied);
    assert.ok(!copied.includes('secret-tok-99'), `Copy leaked secret descendant class: ${copied}`);
    assert.ok(!copied.includes('sec-key-77'), `Copy leaked secret descendant id: ${copied}`);
    assert.ok(!copied.includes('sk_test_hidden_value'), `Copy leaked secret descendant detail: ${copied}`);
    assert.ok(copied.includes('2.9:1 contrast (needs 4.5:1)'), `Copy dropped non-secret sibling detail: ${copied}`);
    const fixBtn = await page.evaluateHandle(() => [...ImpeccableLive.pill.root().querySelectorAll('.checks .foot button')].find((x) => x.textContent.trim() === 'Fix'));
    await fixBtn.click();
    await tick(40);
    const fixDraw = (await page.evaluate(() => window.__sent)).filter((m) => m.draw).at(-1);
    assert.ok(!fixDraw.draw.steer.includes('secret-tok-99'), `Fix leaked secret descendant class: ${fixDraw.draw.steer}`);
    assert.ok(!fixDraw.draw.steer.includes('sec-key-77'), `Fix leaked secret descendant id: ${fixDraw.draw.steer}`);
    assert.ok(!fixDraw.draw.steer.includes('sk_test_hidden_value'), `Fix leaked secret descendant detail: ${fixDraw.draw.steer}`);
    assert.ok(fixDraw.draw.steer.includes('2.9:1 contrast (needs 4.5:1)'), `Fix dropped non-secret sibling detail: ${fixDraw.draw.steer}`);
    await page.evaluate(() => { ImpeccableLive.pill.close(); document.getElementById('wrap-sec').remove(); });
  });
});
