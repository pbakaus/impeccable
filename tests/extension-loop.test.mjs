// Live via Loop (REN-2916): the extension's end of the channel to Loop (account/live/loop.js) on a stubbed Chrome with a
// fake Loop, and the outbound serializer (account/live/outbound.js) and the pill's hand-off in a real Chrome. What it
// guards: with Loop absent or refusing, the pill hears nothing; the account is proved through our server before anything
// else, and a channel goes with the account; Loop owns only a snapshot it was sent, for a lease that lapses; commands run
// once, only for what the person saw; versions only for the current draw; and nothing secret or active leaves in a draw.
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { hostFor, LEASE_MS } from '../extension/account/live/loop.js';
import { isLoopLiveOrigin } from '../extension/walks/guard.js';

const tick = (ms = 5) => new Promise((resolve) => setTimeout(resolve, ms));
const NONCE = 'n'.repeat(32);

/** A stubbed Chrome with one focused window whose active tab is `url`, and Loop as `loop` says (absent or there). */
function world({ url = 'http://localhost:5173/', loop = 'there' } = {}) {
  const heard = { focus: [], bounds: [], activated: [], updated: [], message: [] };
  const toPill = [];
  const started = [];
  const toLoop = [];
  const assertions = [];
  const ports = [];
  const pill = { answer: (m) => (m.cmd ? { outcome: 'done', drawId: pill.drawId } : m.report ? { state: {} } : {}), drawId: null };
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
      onMessage: { addListener: (f) => heard.message.push(f) },
      connectNative(name) {
        const port = {
          name, onMessage: { addListener: (f) => { fromLoop = f; } }, onDisconnect: { addListener: (f) => { disconnect = f; } },
          postMessage: (m) => toLoop.push(m), disconnect() { port.closed = true; },
        };
        ports.push(port);
        if (loop === 'absent') setTimeout(() => { chrome.runtime.lastError = { message: 'Specified native messaging host not found.' }; disconnect?.(); chrome.runtime.lastError = undefined; }, 0);
        return port;
      },
    },
    windows: { WINDOW_ID_NONE: -1, onFocusChanged: { addListener: (f) => heard.focus.push(f) }, onBoundsChanged: { addListener: (f) => heard.bounds.push(f) }, async getLastFocused() { return { ...win }; } },
    tabs: {
      onActivated: { addListener: (f) => heard.activated.push(f) }, onUpdated: { addListener: (f) => heard.updated.push(f) },
      async query() { return [{ ...tab }]; },
      async sendMessage(tabId, message, options) { toPill.push([tabId, options?.documentId, message.liveLoop]); return pill.answer(message.liveLoop); },
    },
    webNavigation: { async getFrame({ tabId }) { return { url: tab.url, documentId: `doc-${tabId}` }; } },
  };
  const session = { async live(path, body) { assertions.push([path, body]); return new Response(JSON.stringify({ assertion: 'asrt-1' }), { status: 200 }); } };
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
  return { heard, toPill, started, toLoop, assertions, say, fromPill, clock, session, win, tab, pill, focusTo, lastState, setReady: (v) => { ready = v; }, ready: async () => ready, port: () => ports.at(-1) };
}

async function serve(w, issuer = () => 'https://api.staging.impeccable.style') {
  const { serveLoop } = await import(`../extension/account/live/loop.js?${Math.random()}`);
  const served = serveLoop({ session: w.session, chosen: Promise.resolve(), issuer, ready: w.ready, start: async (tabId) => { w.started.push(tabId); return `doc-${tabId}`; }, now: w.clock.now });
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
    assert.equal(hostFor('https://api.staging.impeccable.style'), 'style.impeccable.loop_live_staging');
    for (const yes of ['http://localhost:5173/', 'http://127.0.0.1:3000/x', 'http://[::1]:8080/', 'http://shop.localhost/']) assert.equal(isLoopLiveOrigin(yes), true, yes);
    for (const no of ['http://app.localhost/app/x', 'http://api.localhost/', 'http://192.168.1.4:3000/', 'http://fern.test/', 'https://example.com/', 'http://localhost:5173/app/oauth/authorize?x=1', 'file:///x.html']) assert.equal(isLoopLiveOrigin(no), false, no);
  });

  it('with Loop absent, says hello once, the pill hears nothing, and focus changes don’t knock again for a while', async () => {
    const w = world({ loop: 'absent' });
    await serve(w);
    await w.focusTo();
    await w.focusTo();
    assert.deepEqual(w.toLoop, [{ type: 'hello', protoMin: 1, protoMax: 1 }]);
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
    assert.deepEqual([w.started, w.toPill.filter(([, , m]) => m.own)], [[7], [[7, 'doc-7', { own: true, ownerGen: 4, until: LEASE_MS }]]]);
    for (let i = 0; i < 4; i++) { w.clock.pass(1000); await w.say({ type: 'showing', ownerGen: 4, rev: 1 }); }
    assert.equal(w.toPill.filter(([, , m]) => m.renew === 4).length, 4, 'the pill’s own clock is renewed too');
    w.clock.pass(LEASE_MS - 500);
    await tick(600);
    assert.equal(w.toPill.filter(([, , m]) => m.own === false).length, 0, 'renewed while Loop shows it');
    w.clock.pass(1000);
    await tick(600);
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { own: false }], 'past the lease, the bar is back');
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
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { own: false }]);
  });

  it('drops the tab at once when Chrome loses focus, and an older check can’t bring it back', async () => {
    const w = world();
    await serve(w);
    await owned(w, 2);
    w.win.focused = false;
    for (const f of w.heard.focus) f(-1);
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { own: false }], 'at once');
    await tick(80);
    assert.deepEqual(await w.fromPill({ ownerGen: 2, draw: { element: {}, steer: null } }), { ok: false });
  });

  it('lets the channel go with the account', async () => {
    const w = world();
    const served = await serve(w);
    await owned(w, 3);
    served.accountChanged();
    assert.equal(w.port().closed, true);
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { own: false }]);
    await tick(100);
  });

  it('lets the channel go when Live is no longer the person’s', async () => {
    const v = world();
    await serve(v);
    await owned(v, 3);
    v.setReady(false);
    await v.focusTo();
    assert.equal(v.port().closed, true);
    assert.deepEqual(v.toPill.at(-1), [7, 'doc-7', { own: false }]);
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
    assert.deepEqual(w.toPill.at(-1), [7, 'doc-7', { cmd: { kind: 'version', variantId: 'a' }, ownerGen: 3, selGen: 2 }]);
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
    w.pill.drawId = draw.drawId;
    await w.fromPill({ ownerGen: 1, state: { selGen: 1, rev: 2, pick: { name: 'Hero' }, versions: [{ id: 'v1', n: 1 }, { id: 'v2', n: 2 }] } });
    await w.say({ type: 'cmd', cmdId: 'k1', ownerGen: 1, docId: 'doc-7', selGen: 1, rev: w.lastState().rev, kind: 'keep', variantId: 'v2' });
    const keeps = w.toLoop.filter((m) => m.type === 'keep');
    assert.equal(keeps.length, 1);
    assert.deepEqual([keeps[0].drawId, keeps[0].variantId], [draw.drawId, 'v2']);
    await w.say({ type: 'keepAck', txId: 'not-ours', outcome: 'applied' });
    assert.equal(w.toPill.filter(([, , m]) => m.keepAck).length, 0, 'an ack for a keep never sent');
    await w.say({ type: 'keepAck', txId: keeps[0].txId, outcome: 'applied' });
    assert.deepEqual(w.toPill.filter(([, , m]) => m.keepAck).at(-1)[2].keepAck, { txId: keeps[0].txId, outcome: 'applied', ownerGen: 1 });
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
        <svg><image href="https://evil.test/i.png?token=svg1"/></svg>
      </form>`));
    for (const gone of ['steal', 'evil.test', '<script', '<iframe', '<noscript', '<style', '<link', '<base', '<meta', 'sam@northwind', 'u-881', 'hunter2', 'Swordfish', '918273', '482913', 'swordfish', '551177', 'session=abc', 'token=', 'shop.test', 'srcset', 'selected', 'image-set']) {
      assert.ok(!html.includes(gone), `${gone} left: ${html}`);
    }
    for (const kept of ['class="signin"', 'data-state=""', 'id="email"', '>Email<', 'href="/cart"', 'src="/img/hero.png"', 'alt="Hero"', '>Cart<', 'type="password"', 'type="email"', 'color: red', 'url(&quot;/img/bg.png&quot;)']) {
      assert.ok(html.includes(kept), `${kept} missing: ${html}`);
    }
    assert.ok(!/title="t{201,}"/.test(html), 'values capped at 200');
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
      @media (max-width: 600px) { .hero { padding: 8px; } }`));
    for (const gone of ['evil.test', 'sig=123', '#f', 'hunter2', 'u-881', 'javascript']) assert.ok(!css.includes(gone), `${gone} left: ${css}`);
    for (const kept of ['https://cdn.test/bg.png', 'color: rgb(20, 20, 20)', '.name { font-weight: 600; }', 'data:image/png;base64,AAAA', '@media (max-width: 600px)']) assert.ok(css.includes(kept), `${kept} missing: ${css}`);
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
});

// The pill's half (account/live/pill.js) in a real page, driven as the worker would: Loop's line stands in for the bar
// only while owned, and what the designer gets is serialized first.
describe('Live via Loop: the pill', () => {
  let browser, page;
  const src = (f) => readFileSync(new URL(`../extension/account/live/${f}.js`, import.meta.url), 'utf8');
  const worker = (m) => page.evaluate((x) => window.__worker(x), m);
  const sent = () => page.evaluate(() => window.__sent.map((m) => m.liveLoop));
  const barHidden = () => page.evaluate(() => ImpeccableLive.pill.root().querySelector('.pa').hidden);
  before(async () => {
    const { default: puppeteer } = await import('puppeteer');
    browser = await puppeteer.launch({ headless: true });
    page = await browser.newPage();
    await page.setViewport({ width: 1024, height: 700 });
    await page.setContent(`<!doctype html><body style="margin:0;font:16px sans-serif">
      <section id="hero" class="hero" style="margin:80px;padding:24px;width:420px;background:#eee">
        <h1>Plans</h1><input type="password" value="hunter2-Swordfish"><a href="/buy?ref=abc">Buy</a></section>
      <input id="pw" type="password" aria-label="hunter2" style="margin:0 80px;width:200px;height:40px"></body>`);
    await page.evaluate(() => {
      window.__sent = [];
      let listener = null;
      window.chrome = { runtime: { id: 'ext', onMessage: { addListener(f) { listener = f; } },
        async sendMessage(m) { window.__sent.push(m); return m.liveLoop?.draw ? { ok: true, drawId: `d${window.__sent.filter((x) => x.liveLoop?.draw).length}` } : { ok: true }; } } };
      window.__worker = (liveLoop) => new Promise((resolve) => listener({ liveLoop }, { id: 'ext' }, resolve));
    });
    await page.addScriptTag({ content: ['sanitize', 'edits', 'capture', 'render', 'checks', 'outbound', 'pill'].map(src).join('\n') });
  });
  after(async () => { await browser?.close(); });

  it('hides the bar only while Loop owns the tab, and runs Loop’s draw, versions and Keep', async () => {
    assert.deepEqual(await worker({ cmd: { kind: 'steer', text: 'x' }, ownerGen: 1, selGen: 0 }), { outcome: 'refused' }, 'not owned: refused');
    assert.deepEqual(await worker({ report: true }), { state: { selGen: 0, mode: 'pick', pick: null, versions: [], shownVariantId: null } }, 'a report changes nothing');
    assert.deepEqual(await sent(), [], 'nothing goes to the worker before own');
    await worker({ own: true, ownerGen: 1, until: 60_000 });
    const box = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(box.x + 10, box.y + 10);
    await page.mouse.click(box.x + 10, box.y + 10);
    await tick();
    assert.equal(await barHidden(), true, 'the asking card is Loop’s line now');
    const state = (await sent()).filter((m) => m.state).at(-1).state;
    assert.deepEqual([state.selGen, state.pick.name, state.versions], [1, 'Hero', []]);
    // The pick itself asks for versions; a steer asks again with its words.
    assert.deepEqual((await sent()).filter((m) => m.draw).map((m) => [m.ownerGen, m.draw.steer]), [[1, null]]);
    assert.deepEqual(await worker({ cmd: { kind: 'steer', text: 'warmer' }, ownerGen: 2, selGen: 1 }), { outcome: 'refused' }, 'another ownership');
    assert.deepEqual(await worker({ cmd: { kind: 'steer', text: 'warmer' }, ownerGen: 1, selGen: 0 }), { outcome: 'stale' }, 'an older pick');
    assert.deepEqual(await worker({ cmd: { kind: 'steer', text: 'warmer' }, ownerGen: 1, selGen: 1 }), { outcome: 'done' });
    assert.deepEqual((await sent()).filter((m) => m.cancel).map((m) => m.cancel), ['d1'], 'the pick’s draw is cancelled');
    assert.deepEqual((await sent()).filter((m) => m.draw).map((m) => m.draw.steer), [null, 'warmer']);
    const draw = (await sent()).filter((m) => m.draw).at(-1).draw;
    assert.ok(draw.element.html.includes('<h1>Plans</h1>') && !draw.element.html.includes('hunter2') && !draw.element.html.includes('ref=abc'), draw.element.html);
    await tick();
    await worker({ ownerGen: 1, versions: { drawId: 'd2', variants: [{ id: 'v1', n: 1, html: '<section class="hero"><h1>One</h1><script>window.ran=1</script></section>', css: '' }, { id: 'v2', n: 2, html: '<section class="hero"><h1>Two</h1></section>', css: '' }] } });
    assert.equal(await page.evaluate(() => document.querySelector('[data-live-variant] h1')?.textContent), 'One');
    assert.equal(await page.evaluate(() => window.ran), undefined, 'rendered through the sanitizer');
    assert.deepEqual(await worker({ cmd: { kind: 'version', variantId: 'v2' }, ownerGen: 1, selGen: 1 }), { outcome: 'done' });
    assert.equal(await page.evaluate(() => document.querySelector('[data-live-variant] h1')?.textContent), 'Two');
    assert.deepEqual((await sent()).filter((m) => m.state).at(-1).state.shownVariantId, 'v2');
    // Enter keeps through the clipboard only without Loop: here it does nothing.
    await page.keyboard.press('Enter');
    // Keep: the pill answers with its draw; the worker sends it to the designer, never the clipboard.
    assert.deepEqual(await worker({ cmd: { kind: 'keep', variantId: 'v2' }, ownerGen: 1, selGen: 1 }), { outcome: 'done', drawId: 'd2' });
    assert.equal((await sent()).filter((m) => m.keep).length, 0);
    // Loop lets go: the designer's versions go with it, and the bar is back to ask again.
    await worker({ own: false });
    assert.equal(await barHidden(), false);
    assert.equal(await page.evaluate(() => document.querySelector('[data-live-variant]')), null);
    assert.match(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.pa').textContent), /Bolder/, 'the asking card');
  });

  it('keeps its own lease clock, and names a secret pick by its tag', async () => {
    await worker({ own: true, ownerGen: 7, until: 400 });
    assert.deepEqual(await worker({ cmd: { kind: 'letGo' }, ownerGen: 7, selGen: 1 }), { outcome: 'done' });
    const pw = await (await page.$('#pw')).boundingBox();
    await page.mouse.move(pw.x + 5, pw.y + 5);
    await page.mouse.click(pw.x + 5, pw.y + 5);
    await tick();
    const last = (await sent()).filter((m) => m.state).at(-1).state;
    assert.equal(last.pick.name, 'input', 'never its aria-label');
    assert.equal((await sent()).filter((m) => m.draw).at(-1).draw.element.name, 'input');
    assert.equal(await barHidden(), true);
    // No renewal: past its own clock the bar is back, worker or no worker.
    await new Promise((resolve) => setTimeout(resolve, 1100));
    assert.equal(await barHidden(), false);
    assert.deepEqual(await worker({ cmd: { kind: 'letGo' }, ownerGen: 7, selGen: last.selGen }), { outcome: 'refused' });
  });
});
