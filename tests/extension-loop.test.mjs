// Live via Loop (REN-2916): the extension's end of the channel to Loop (account/live/loop.js) on a stubbed Chrome with a
// fake Loop, and the outbound serializer (account/live/outbound.js) in a real Chrome. What it guards: with Loop absent
// or refusing, the pill hears nothing; the account is proved through our server before anything else; Loop owns only
// the snapshot it was sent, for a lease that lapses; commands run only for what the person saw; versions only for the
// current draw; and nothing secret or active leaves in a draw.
import { describe, it, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { hostFor, LEASE_MS } from '../extension/account/live/loop.js';
import { isLoopLiveOrigin } from '../extension/walks/guard.js';

const tick = () => new Promise((resolve) => setTimeout(resolve, 5));

/** A stubbed Chrome with one focused window whose active tab is `url`, and Loop as `loop` says (absent, refusing or there). */
function world({ url = 'http://localhost:5173/', loop = 'there' } = {}) {
  const heard = { focus: [], bounds: [], activated: [], updated: [], message: [] };
  const toPill = [];
  const injected = [];
  const toLoop = [];
  const assertions = [];
  let fromLoop = null;
  let disconnect = null;
  let t = 1_000_000;
  const clock = { now: () => t, pass: (ms) => { t += ms; } };
  const win = { id: 1, focused: true, left: 0, top: 25, width: 1440, height: 875 };
  globalThis.chrome = {
    runtime: {
      id: 'ext', lastError: undefined,
      onMessage: { addListener: (f) => heard.message.push(f) },
      connectNative(name) {
        const port = {
          name,
          onMessage: { addListener: (f) => { fromLoop = f; } },
          onDisconnect: { addListener: (f) => { disconnect = f; } },
          postMessage: (m) => toLoop.push(m),
          disconnect() {},
        };
        if (loop === 'absent') setTimeout(() => { chrome.runtime.lastError = { message: 'Specified native messaging host not found.' }; disconnect?.(); chrome.runtime.lastError = undefined; }, 0);
        return port;
      },
    },
    windows: { onFocusChanged: { addListener: (f) => heard.focus.push(f) }, onBoundsChanged: { addListener: (f) => heard.bounds.push(f) }, async getLastFocused() { return win; } },
    tabs: {
      onActivated: { addListener: (f) => heard.activated.push(f) }, onUpdated: { addListener: (f) => heard.updated.push(f) },
      async query() { return [{ id: 7, url, title: 'Fernbook' }]; },
      async sendMessage(tabId, message) { toPill.push([tabId, message.liveLoop]); return message.liveLoop.cmd ? { outcome: 'done' } : {}; },
    },
    webNavigation: { async getFrame({ tabId }) { return { url, documentId: `doc-${tabId}` }; } },
  };
  const session = { async live(path, body) { assertions.push([path, body]); return new Response(JSON.stringify({ assertion: 'asrt-1' }), { status: 200 }); } };
  const say = async (m) => { fromLoop?.(m); await tick(); };
  const pill = async (liveLoop, sender = {}) => {
    let answer;
    for (const f of heard.message) f({ liveLoop }, { id: 'ext', frameId: 0, tab: { id: 7, title: 'Fernbook' }, documentId: 'doc-7', url, ...sender }, (a) => { answer = a; });
    await tick();
    return answer;
  };
  return { heard, toPill, injected, toLoop, assertions, say, pill, clock, session, win, focusChanged: async () => { for (const f of heard.focus) f(); await tick(); } };
}

async function serve(w, issuer = 'https://api.staging.impeccable.style') {
  const { serveLoop } = await import(`../extension/account/live/loop.js?${Math.random()}`);
  const served = serveLoop({ session: w.session, chosen: Promise.resolve(), issuer: () => issuer, ready: async () => true, inject: async (tabId) => { w.injected.push(tabId); }, now: w.clock.now });
  await tick();
  return served;
}

/** Through the handshake to a welcomed channel. */
async function welcomed(w) {
  await w.say({ type: 'challenge', nonce: 'n'.repeat(32) });
  await w.say({ type: 'welcome', proto: 1 });
}

describe('Live via Loop: the extension’s end', () => {
  it('names the host for the server in use, and takes loopback apps only', () => {
    assert.equal(hostFor('https://api.impeccable.style'), 'style.impeccable.loop_live');
    assert.equal(hostFor('https://api.staging.impeccable.style'), 'style.impeccable.loop_live_staging');
    for (const yes of ['http://localhost:5173/', 'http://127.0.0.1:3000/x', 'http://[::1]:8080/', 'http://shop.localhost/']) assert.equal(isLoopLiveOrigin(yes), true, yes);
    for (const no of ['http://app.localhost/app/x', 'http://api.localhost/', 'http://192.168.1.4:3000/', 'http://fern.test/', 'https://example.com/', 'http://localhost:5173/app/oauth/authorize?x=1', 'file:///x.html']) assert.equal(isLoopLiveOrigin(no), false, no);
  });

  it('with Loop absent, says hello once and the pill hears nothing', async () => {
    const w = world({ loop: 'absent' });
    await serve(w);
    await tick();
    assert.deepEqual(w.toLoop, [{ type: 'hello', protoMin: 1, protoMax: 1 }]);
    assert.deepEqual([w.toPill, w.injected, w.assertions], [[], [], []]);
    // The pill's own messages are refused: nothing owns its tab.
    assert.deepEqual(await w.pill({ draw: { element: {}, steer: '' } }), { ok: false });
  });

  it('with Loop refusing, closes, leaves the pill alone, and doesn’t ask again for a minute', async () => {
    const w = world();
    await serve(w);
    await w.say({ type: 'refuse', reason: 'update' });
    await w.focusChanged();
    assert.equal(w.toLoop.filter((m) => m.type === 'hello').length, 1);
    assert.deepEqual([w.toPill, w.injected], [[], []]);
    w.clock.pass(61_000);
    await w.focusChanged();
    assert.equal(w.toLoop.filter((m) => m.type === 'hello').length, 2, 'asked again after a minute');
  });

  it('proves the account through our server before anything else, and says where the window is', async () => {
    const w = world();
    await serve(w);
    await w.say({ type: 'own', ownerGen: 1, rev: 0 });
    assert.deepEqual(w.toPill, [], 'nothing before the welcome');
    await w.say({ type: 'challenge', nonce: 'n'.repeat(32) });
    assert.deepEqual(w.assertions, [['/live/loop-assertion', { nonce: 'n'.repeat(32) }]]);
    assert.deepEqual(w.toLoop.at(-1), { type: 'assertion', assertion: 'asrt-1', nonce: 'n'.repeat(32) });
    await w.say({ type: 'welcome', proto: 1 });
    assert.deepEqual(w.toLoop.find((m) => m.type === 'focus'), { type: 'focus', windowBounds: { left: 0, top: 25, width: 1440, height: 875 } });
    const state = w.toLoop.find((m) => m.type === 'state');
    assert.deepEqual([state.tabId, state.docId, state.selGen, state.rev, state.tabLabel, state.versions], [7, 'doc-7', 0, 0, 'Fernbook', []]);
  });

  it('hands the tab over only on own for the snapshot sent, and takes it back when the lease lapses', async () => {
    const w = world();
    await serve(w);
    await welcomed(w);
    await w.say({ type: 'own', ownerGen: 4, rev: 9 });
    assert.deepEqual(w.toPill, [], 'an own for another rev changes nothing');
    await w.say({ type: 'own', ownerGen: 4, rev: 0 });
    assert.deepEqual([w.injected, w.toPill], [[7], [[7, { own: true, ownerGen: 4 }]]]);
    for (let i = 0; i < 4; i++) { w.clock.pass(1000); await w.say({ type: 'showing', ownerGen: 4, rev: 0 }); }
    w.clock.pass(LEASE_MS - 500);
    await new Promise((resolve) => setTimeout(resolve, 600));
    assert.deepEqual(w.toPill.length, 1, 'renewed while Loop shows it');
    w.clock.pass(1000);
    await new Promise((resolve) => setTimeout(resolve, 600));
    assert.deepEqual(w.toPill.at(-1), [7, { own: false }], 'past the lease, the bar is back');
  });

  it('drops the tab the moment focus leaves for a remote page', async () => {
    const w = world();
    await serve(w);
    await welcomed(w);
    await w.say({ type: 'own', ownerGen: 2, rev: 0 });
    globalThis.chrome.tabs.query = async () => [{ id: 7, url: 'https://example.com/', title: 'x' }];
    await w.focusChanged();
    assert.deepEqual(w.toLoop.at(-1), { type: 'blur' });
    assert.deepEqual(w.toPill.at(-1), [7, { own: false }]);
  });

  it('runs a command only for what the person saw, once', async () => {
    const w = world();
    await serve(w);
    await welcomed(w);
    await w.say({ type: 'own', ownerGen: 3, rev: 0 });
    await w.pill({ state: { selGen: 2, rev: 5, mode: 'pick', pick: { name: 'Hero' }, versions: [{ id: 'a', n: 1 }] } });
    const cmd = (over) => w.say({ type: 'cmd', cmdId: `c-${Math.random()}`, ownerGen: 3, docId: 'doc-7', selGen: 2, rev: 5, kind: 'version', variantId: 'a', ...over });
    const acks = () => w.toLoop.filter((m) => m.type === 'ack').map((m) => m.outcome);
    await cmd({ ownerGen: 2 });
    await cmd({ selGen: 1 });
    await cmd({ docId: 'doc-other' });
    await cmd({ kind: 'keep', rev: 4 });
    await cmd({ kind: 'delete' });
    await cmd({});
    assert.deepEqual(acks(), ['refused', 'stale', 'stale', 'stale', 'refused', 'done']);
    assert.deepEqual(w.toPill.at(-1), [7, { cmd: { kind: 'version', variantId: 'a' }, ownerGen: 3, selGen: 2 }]);
    const sent = w.toPill.length;
    await w.say({ type: 'cmd', cmdId: 'same', ownerGen: 3, docId: 'doc-7', selGen: 2, rev: 5, kind: 'letGo' });
    await w.say({ type: 'cmd', cmdId: 'same', ownerGen: 3, docId: 'doc-7', selGen: 2, rev: 5, kind: 'letGo' });
    assert.equal(w.toPill.length, sent + 1, 'a repeated cmdId runs once');
    assert.deepEqual(acks().slice(-2), ['done', 'done']);
  });

  it('sends a draw for the owned pick, and takes versions only for that draw', async () => {
    const w = world();
    await serve(w);
    await welcomed(w);
    assert.deepEqual(await w.pill({ draw: { element: { name: 'Hero', html: '<p>x</p>', css: '' }, steer: '' } }), { ok: false }, 'not owned yet');
    await w.say({ type: 'own', ownerGen: 1, rev: 0 });
    await w.pill({ state: { selGen: 1, rev: 1, mode: 'pick', pick: { name: 'Hero' }, versions: [] } });
    const first = await w.pill({ draw: { element: { name: 'Hero', html: '<p>x</p>', css: '' }, steer: null } });
    assert.equal(first.ok, true);
    assert.equal(w.toLoop.find((m) => m.type === 'draw').steer, null, 'a pick draws with no steer');
    const answer = await w.pill({ draw: { element: { name: 'Hero', html: '<p>x</p>', css: 'p { color: red }' }, steer: 'warmer' } });
    const draw = w.toLoop.filter((m) => m.type === 'draw').at(-1);
    assert.deepEqual(answer, { ok: true, drawId: draw.drawId });
    assert.deepEqual([draw.docId, draw.selGen, draw.origin, draw.element.name, draw.steer], ['doc-7', 1, 'http://localhost:5173', 'Hero', 'warmer']);
    assert.equal(await w.pill({ draw: { element: { name: 'Hero', html: 'x'.repeat(300 * 1024), css: '' }, steer: '' } }).then((a) => a.why), 'too-big');
    const variants = [{ id: 'v1', n: 1, html: '<p>1</p>', css: '' }, { id: 'v2', n: 2, html: '<p>2</p>' }];
    await w.say({ type: 'versions', drawId: 'someone-else', variants });
    assert.equal(w.toPill.filter(([, m]) => m.versions).length, 0);
    await w.say({ type: 'versions', drawId: draw.drawId, variants: [...variants, { id: 'big', n: 3, html: 'x'.repeat(70 * 1024) }] });
    assert.deepEqual(w.toPill.find(([, m]) => m.versions)[1].versions, { drawId: draw.drawId, variants: [{ id: 'v1', n: 1, html: '<p>1</p>', css: '' }, { id: 'v2', n: 2, html: '<p>2</p>', css: '' }] });
    // A new draw cancels the last one at Loop.
    await w.pill({ draw: { element: { name: 'Hero', html: '<p>x</p>', css: '' }, steer: 'cooler' } });
    assert.deepEqual(w.toLoop.filter((m) => m.type === 'cancel').at(-1), { type: 'cancel', drawId: draw.drawId });
  });

  it('hears no page and no other site', async () => {
    const w = world();
    await serve(w);
    await welcomed(w);
    await w.say({ type: 'own', ownerGen: 1, rev: 0 });
    assert.equal(await w.pill({ draw: { element: {}, steer: '' } }, { url: 'https://example.com/' }), undefined);
    assert.equal(await w.pill({ draw: { element: {}, steer: '' } }, { id: 'another-extension' }), undefined);
    assert.equal(await w.pill({ draw: { element: {}, steer: '' } }, { documentId: 'doc-old' }).then((a) => a.ok), false);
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
      </form>`));
    for (const gone of ['steal', 'evil.test', '<script', '<iframe', '<noscript', 'sam@northwind', 'u-881', 'hunter2', 'Swordfish', '918273', '482913', 'swordfish', '551177', 'session=abc', 'token=zzz', 'shop.test', 'srcset', 'selected']) {
      assert.ok(!html.includes(gone), `${gone} left: ${html}`);
    }
    for (const kept of ['class="signin"', 'data-state=""', 'id="email"', '>Email<', 'href="/cart"', 'src="/img/hero.png"', 'alt="Hero"', '>Cart<', 'type="password"', 'type="email"']) {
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
        <h1>Plans</h1><input type="password" value="hunter2-Swordfish"><a href="/buy?ref=abc">Buy</a></section></body>`);
    await page.evaluate(() => {
      window.__sent = [];
      let listener = null;
      window.chrome = { runtime: { id: 'ext', onMessage: { addListener(f) { listener = f; } },
        async sendMessage(m) { window.__sent.push(m); return m.liveLoop?.draw ? { ok: true, drawId: 'd1' } : { ok: true }; } } };
      window.__worker = (liveLoop) => new Promise((resolve) => listener({ liveLoop }, { id: 'ext' }, resolve));
    });
    await page.addScriptTag({ content: ['sanitize', 'edits', 'capture', 'render', 'checks', 'outbound', 'pill'].map(src).join('\n') });
  });
  after(async () => { await browser?.close(); });

  it('hides the bar only while Loop owns the tab, and runs Loop’s draw, versions and Keep', async () => {
    assert.deepEqual(await worker({ cmd: { kind: 'steer', text: 'x' }, selGen: 0 }), { outcome: 'refused' }, 'not owned: refused');
    assert.deepEqual(await sent(), [], 'nothing goes to the worker before own');
    await worker({ own: true, ownerGen: 1 });
    const box = await (await page.$('#hero')).boundingBox();
    await page.mouse.move(box.x + 10, box.y + 10);
    await page.mouse.click(box.x + 10, box.y + 10);
    await tick();
    assert.equal(await barHidden(), true, 'the asking card is Loop’s line now');
    const state = (await sent()).filter((m) => m.state).at(-1).state;
    assert.deepEqual([state.selGen, state.pick.name, state.versions], [1, 'Hero', []]);
    // The pick itself asks for versions; a steer asks again with its words.
    assert.deepEqual((await sent()).filter((m) => m.draw).map((m) => m.draw.steer), [null]);
    assert.deepEqual(await worker({ cmd: { kind: 'steer', text: 'warmer' }, selGen: 0 }), { outcome: 'stale' }, 'an older pick');
    assert.deepEqual(await worker({ cmd: { kind: 'steer', text: 'warmer' }, selGen: 1 }), { outcome: 'done' });
    assert.deepEqual((await sent()).filter((m) => m.draw).map((m) => m.draw.steer), [null, 'warmer']);
    const draw = (await sent()).filter((m) => m.draw).at(-1).draw;
    assert.ok(draw.element.html.includes('<h1>Plans</h1>') && !draw.element.html.includes('hunter2') && !draw.element.html.includes('ref=abc'), draw.element.html);
    await tick();
    await worker({ versions: { drawId: 'd1', variants: [{ id: 'v1', n: 1, html: '<section class="hero"><h1>One</h1><script>window.ran=1</script></section>', css: '' }, { id: 'v2', n: 2, html: '<section class="hero"><h1>Two</h1></section>', css: '' }] } });
    assert.equal(await page.evaluate(() => document.querySelector('[data-live-variant] h1')?.textContent), 'One');
    assert.equal(await page.evaluate(() => window.ran), undefined, 'rendered through the sanitizer');
    assert.deepEqual(await worker({ cmd: { kind: 'version', variantId: 'v2' }, selGen: 1 }), { outcome: 'done' });
    assert.equal(await page.evaluate(() => document.querySelector('[data-live-variant] h1')?.textContent), 'Two');
    assert.deepEqual((await sent()).filter((m) => m.state).at(-1).state.shownVariantId, 'v2');
    // Enter keeps through the clipboard only without Loop: here it does nothing.
    await page.keyboard.press('Enter');
    assert.deepEqual(await worker({ cmd: { kind: 'keep', variantId: 'v2' }, selGen: 1 }), { outcome: 'done' });
    assert.deepEqual((await sent()).filter((m) => m.keep).map((m) => m.keep), [{ drawId: 'd1', variantId: 'v2' }]);
    // The lease lapses: the pill has its bar again, with the versions still there.
    await worker({ own: false });
    assert.equal(await barHidden(), false);
    assert.match(await page.evaluate(() => ImpeccableLive.pill.root().querySelector('.pa').textContent), /Original/);
  });
});
