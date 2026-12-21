// The person's own agent in their Chrome (extension/walks/agent.js, REN-2053): what the CLI's relay sends over native
// messaging, what the person is asked in the side panel, and what the agent may and may not reach.
import { after, describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

import { stageStore } from '../scripts/lib/extension-manifests.js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const MANIFEST = JSON.parse(readFileSync(path.join(ROOT, 'extension/manifest.json'), 'utf8'));

describe('agent host', () => {
  // Chrome starts the CLI's host only for an origin its manifest lists: the developer build's pinned ID must be there.
  it('is reachable from the developer build, whose key pins an ID the CLI admits', () => {
    const hex = createHash('sha256').update(Buffer.from(MANIFEST.key, 'base64')).digest('hex').slice(0, 32);
    const id = [...hex].map((c) => String.fromCharCode(97 + parseInt(c, 16))).join('');
    const ids = readFileSync(path.join(ROOT, 'crates/mcp/src/browser.rs'), 'utf8').match(/pub const EXTENSION_IDS: &\[&str\] = &\[([^\]]*)\]/)[1];
    assert.ok(ids.includes(`"${id}"`), `${id} is not in EXTENSION_IDS`);
    assert.ok(MANIFEST.permissions.includes('nativeMessaging'));
  });

  // The store build carries the agent's line to the CLI as well as Live's to Loop (REN-2053, REN-3189; ruled 8 Dec:
  // a core draw). Its build switch is on there, held to production like the rest.
  it('is switched on in the store build', () => {
    const root = path.join(mkdtempSync(path.join(tmpdir(), 'impeccable-agent-')), 'extension');
    try {
      stageStore(path.join(ROOT, 'extension'), root);
      assert.match(readFileSync(path.join(root, 'shared/build.js'), 'utf8'), /devHosts: false, agent: true/);
      assert.match(readFileSync(path.join(root, 'walks/agent.js'), 'utf8'), /if \(BUILD\.agent && typeof chrome\.runtime\.connectNative === 'function'\)/);
    } finally {
      rmSync(path.dirname(root), { recursive: true, force: true });
    }
  });
});

// The decider, 15 Nov: the person's own agent may use our staging app, but never its pages that sign in, consent,
// mint or revoke a credential, hold the account or billing, or answer Needs you; never production; never for a persona.
describe('agent on our staging app', async () => {
  const { isOwnPage, verdict } = await import('../extension/walks/guard.js');
  const STAGING = 'https://app.impeccable-staging.style';
  it('opens the staging app for an agent, and none of its sensitive pages, however the path is written', () => {
    for (const path of ['/app/acme', '/app/acme/runs/r1', '/app/-/worlds', '/app/acme/personas/mira', '/app/-/me', '/app/acme/apps/web']) assert.equal(isOwnPage(`${STAGING}${path}`, true), false, path);
    for (const path of ['/app/login', '/app/logout', '/app/oauth/authorize', '/app/cli/authorize', '/app/-/account', '/app/-/account/grants', '/app/acme/account', '/app/-/billing/checkout',
      '/app/acme/setup', '/app/-/setup', '/app/acme/needs-you', '/app/-/needs-you', '/app/acme/api/setup-token', '/app/acme/api/needs-you/answer', '/app/-/api/needs-you/answer',
      '/app/-/me/agent', '/app/-/me/trial', '/billing/portal/1', '/app/ACME/Account', '/app/acme//account', '/app/%61cme/%61ccount', '/app/acme/account/', '/join',
      '/app/-/team', '/app/-/team/invite', '/app/-/team/seat', '/app/-/invites/accept', '/app/-/join', '/app/-/connect', '/app/discord/connect', '/app/-/terms/accept', '/app/acme/api/terms/accept',
      '/app/acme/api/account/identity', '/app/acme/api/repos/web/preview-auth/basic', '/app/acme/api/repos/web/before-sign-in', '/app/acme/-/rpc/account', '/pro/welcome', '/cli/v1/x', '/mcp']) {
      assert.equal(isOwnPage(`${STAGING}${path}`, true), true, path);
    }
  });
  it('refuses a write to a refused page from an allowed one, and lets the app’s own work through', () => {
    const write = (path) => verdict({ resourceType: 'Fetch', frameId: 'main', request: { url: `${STAGING}${path}`, method: 'POST' } }, 'main', [STAGING], [STAGING], true);
    assert.deepEqual([write('/app/acme/api/needs-you/answer'), write('/app/acme/api/setup-token'), write('/app/acme/api/attention/put-off')], ['refuse', 'refuse', 'continue']);
    // A refused page is refused to a script's or a frame's GET too (some act: sign out, a billing portal), and blocked as the page.
    const ask = (path, resourceType, method = 'GET', frameId = 'main') => verdict({ resourceType, frameId, request: { url: `${STAGING}${path}`, method } }, 'main', [STAGING], [STAGING], true);
    assert.deepEqual([ask('/app/logout', 'Fetch'), ask('/billing/portal/1', 'Document', 'GET', 'sub'), ask('/app/acme/-/rpc/account', 'XHR'), ask('/app/-/account', 'Document'), ask('/app/acme/runs', 'Fetch')],
      ['refuse', 'refuse', 'refuse', 'block', 'continue']);
    // Pages the agent may look at, never write to: an app's credentials and test accounts (form actions in the query),
    // a repository taken out, the person's notifications, support and Home.
    assert.deepEqual([ask('/app/acme/apps/web?/accountEdit', 'Document', 'POST'), ask('/app/acme/apps/web/site?/lock', 'Fetch', 'POST'), ask('/app/acme/repos?/remove', 'Fetch', 'POST'),
      ask('/app/-/notifications', 'Fetch', 'POST'), ask('/app/-/support', 'Fetch', 'POST'), ask('/app/acme/apps/web', 'Document'), ask('/app/-/me', 'Document')], ['block', 'refuse', 'refuse', 'refuse', 'refuse', 'continue', 'continue']);
    // A persona walk's reads are as they were.
    assert.equal(verdict({ resourceType: 'Fetch', frameId: 'main', request: { url: `${STAGING}/app/logout`, method: 'GET' } }, 'main', ['http://localhost:3000'], ['http://localhost:3000']), 'continue');
  });
  it('keeps production, the API and admin hosts, http and other ports, and every persona walk refused', () => {
    for (const url of ['https://app.impeccable.style/app/acme', 'https://api.impeccable-staging.style/mcp', 'https://admin.impeccable-staging.style/admin/today', 'https://impeccable-staging.style/app/acme',
      'http://app.impeccable-staging.style/app/acme', 'https://app.impeccable-staging.style:8443/app/acme']) assert.equal(isOwnPage(url, true), true, url);
    assert.equal(isOwnPage(`${STAGING}/app/acme`), true, 'a persona walk');
  });

  it('allows app.localhost and api.localhost for agents only in unpacked dev builds, never the store build or persona walks', async () => {
    for (const url of ['http://app.localhost:5173/app/acme', 'http://api.localhost:8787/health', 'https://app.localhost/']) {
      assert.equal(isOwnPage(url, true, true), false, `dev agent allows ${url}`);
      assert.equal(isOwnPage(url, true, false), true, `store agent refuses ${url}`);
      assert.equal(isOwnPage(url, false, true), true, `dev persona refuses ${url}`);
    }
    // OAuth consent path stays refused on every host, including encoded/double-slash variants.
    for (const bad of ['http://app.localhost:5173/app/oauth/authorize', 'http://app.localhost:5173/app//oauth/authorize', 'http://app.localhost:5173/app/%6fauth/authorize']) {
      assert.equal(isOwnPage(bad, true, true), true, `consent stays refused: ${bad}`);
    }
    // Verify the staged store build itself locks app.localhost / api.localhost out via shared/build.js (devHosts: false).
    const root = path.join(mkdtempSync(path.join(tmpdir(), 'impeccable-store-guard-')), 'extension');
    try {
      stageStore(path.join(ROOT, 'extension'), root);
      const { isOwnPage: storeIsOwnPage } = await import(`${path.join(root, 'walks/guard.js')}?t=${Date.now()}`);
      assert.equal(storeIsOwnPage('http://app.localhost:5173/app/acme', true), true);
      assert.equal(storeIsOwnPage('http://api.localhost:8787/health', true), true);
    } finally {
      rmSync(path.dirname(root), { recursive: true, force: true });
    }
  });
});

describe('agent log redaction', async () => {
  const { redactUrl, redactText, formatConsoleArgs } = await import('../extension/walks/redact.js');
  it('strips credentials, queries, fragments, secret path segments, and card numbers from URLs', () => {
    assert.equal(redactUrl('https://user:pass@api.example.com/v1/items?token=abc&code=123#access_token=xyz'), 'https://api.example.com/v1/items');
    assert.equal(redactUrl('https://example.com/auth/reset/secret-token-999/confirm'), 'https://example.com/auth/reset/[redacted]/confirm');
    assert.equal(redactUrl('https://shop.example/pay/4242-4242-4242-4242/receipt'), 'https://shop.example/pay/[redacted]/receipt');
    assert.equal(redactUrl('//cdn.example/auth/tok999?key=secret#frag'), '//cdn.example/auth/[redacted]');
    assert.equal(redactUrl('/api/save?key=secret#access_token=xyz'), '/api/save');
    assert.equal(redactUrl('data:text/html,secret'), 'data:');
    // Percent-encoded keywords, double encoding, encoded separators, empty segments, encoded queries, and malformed %.
    for (const encoded of [
      'https://example.com/%72eset/opaque-reset-credential',
      'https://example.com/%2572eset/opaque-reset-credential',
      'https://example.com/reset%2fopaque-reset-credential',
      'https://example.com/reset//opaque-reset-credential',
      'https://example.com/%ZZ/opaque-reset-credential',
    ]) {
      const cleaned = redactUrl(encoded);
      assert.ok(!cleaned.includes('opaque-reset-credential'), `leaked encoded credential from ${encoded}: ${cleaned}`);
    }
    assert.equal(redactUrl('https://example.com/users/42%3Ftoken=secret'), 'https://example.com/users/42');
    // Malformed URLs fail closed without infinite recursion.
    assert.equal(redactUrl('https://%'), '[redacted]');
    assert.equal(redactUrl('//%'), '[redacted]');
    assert.equal(redactText('fetch failed for https://% and //%'), 'fetch failed for [redacted] and [redacted]');
  });
  it('scrubs full cookie/authorization values, relative/query URLs, JWTs, API keys, labeled secrets, and card numbers from text', () => {
    const out = redactText('Failed https://ex.test/p?key=123 //cdn.test/v1?k=secret /api/save?api_key=abc#access_token=zzz ?key=baresecret #access_token=fragsecret Bearer abcdef123456 eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U ghp_1234567890abcdef {"password": "hunter22"} card 4242 4242 4242 4242');
    for (const secret of ['key=123', 'k=secret', 'api_key=abc', 'access_token=zzz', 'baresecret', 'fragsecret', 'abcdef123456', 'eyJhbGci', 'ghp_1234567890abcdef', 'hunter22', '4242 4242']) {
      assert.ok(!out.includes(secret), `leaked ${secret} in: ${out}`);
    }
    assert.ok(out.includes('https://ex.test/p'));
    assert.ok(out.includes('//cdn.test/v1'));
    assert.ok(out.includes('/api/save'));
    // Multi-pair Cookie / Set-Cookie / Authorization values must not stop at ';'.
    const headers = redactText('Cookie: a=1; sid=secret999; theme=dark\nSet-Cookie: sess=tok888; HttpOnly; Secure\nAuthorization: CustomScheme secret777; extra=leak555');
    for (const secret of ['secret999', 'tok888', 'secret777', 'leak555']) {
      assert.ok(!headers.includes(secret), `leaked ${secret} in: ${headers}`);
    }
  });
  it('omits DOM node values and object previews when formatting console arguments', () => {
    const out = formatConsoleArgs([
      { type: 'string', value: 'Submit failed' },
      { type: 'object', subtype: 'node', description: 'input#secret-value' },
      { type: 'object', className: 'HTMLInputElement', preview: { properties: [{ name: 'value', value: 'hunter22' }] } },
    ]);
    assert.equal(out, 'Submit failed [DOMNode] [HTMLInputElement]');
    assert.ok(!out.includes('hunter22'));
  });
});

describe('agent session', () => {
  const listeners = {};
  const event = (name) => ({ addListener(callback) { (listeners[name] ??= []).push(callback); } });
  const area = () => {
    const kept = {};
    return {
      kept,
      async get(key) { return typeof key === 'string' ? { [key]: kept[key] } : Array.isArray(key) ? Object.fromEntries(key.map((k) => [k, kept[k]])) : { ...key }; },
      async set(values) { Object.assign(kept, values); },
      async remove(key) { for (const k of [key].flat()) delete kept[k]; },
    };
  };
  // The host's end of the port: what the extension posts, and a way to send it a frame.
  const posted = [];
  let toExtension = null;
  let hostGone = null;
  const ports = [];
  const sent = [];
  const args = [];
  let navigations = 0;
  let url = 'about:blank';
  const fire = (method, params) => { for (const listener of listeners['debugger-event'] ?? []) listener({ tabId: 11 }, method, params); };
  const TREE = [
    { nodeId: '1', role: { value: 'RootWebArea' }, name: { value: 'Issues' }, childIds: ['2', '3', '5', '6', '8'] },
    { nodeId: '2', role: { value: 'heading' }, name: { value: 'Active issues' }, childIds: [] },
    { nodeId: '3', role: { value: 'generic' }, childIds: ['4'] },
    { nodeId: '4', role: { value: 'button' }, name: { value: 'New issue' }, backendDOMNodeId: 40, childIds: [] },
    { nodeId: '5', role: { value: 'textbox' }, name: { value: 'Password' }, value: { value: 'hunter22' }, backendDOMNodeId: 50, childIds: [] },
    // The page that found REN-2935: a one-time-code box whose aria-label, id, class and text hold the code, and a card
    // number field named by its number.
    { nodeId: '6', role: { value: 'textbox' }, name: { value: '918273' }, description: { value: 'Code 918273' }, value: { value: '918273' }, properties: [{ name: 'focusable', value: { type: 'booleanOrUndefined', value: true } }, { name: 'keyshortcuts', value: { type: 'string', value: '918273' } }, { name: 'describedby', value: { type: 'idrefList', relatedNodes: [{ backendDOMNodeId: 61, text: '918273' }] } }], backendDOMNodeId: 60, childIds: ['7'] },
    { nodeId: '7', role: { value: 'StaticText' }, name: { value: '918273' }, childIds: [] },
    { nodeId: '8', role: { value: 'textbox' }, name: { value: 'Card 4242 4242 4242 4242' }, value: { value: '4242 4242 4242 4242' }, backendDOMNodeId: 80, childIds: [] },
  ];
  const ELEMENTS = {
    50: { nodeName: 'INPUT', attributes: ['type', 'password'] },
    60: { nodeName: 'TEXTAREA', attributes: ['id', 'otp-918273', 'class', 'code-918273', 'aria-label', '918273', 'autocomplete', 'one-time-code'] },
    80: { nodeName: 'INPUT', attributes: ['autocomplete', 'cc-number', 'aria-label', 'Card 4242 4242 4242 4242'] },
  };
  const answers = {
    'Page.getFrameTree': () => ({ frameTree: { frame: { id: 'main', loaderId: 'l1', url } } }),
    'Page.navigate': ({ url: to }) => {
      const loaderId = `nav-${(navigations += 1)}`;
      setTimeout(() => { url = to; fire('Page.frameNavigated', { frame: { id: 'main', loaderId, url: to } }); fire('Page.lifecycleEvent', { frameId: 'main', name: 'load', loaderId }); }, 1);
      return { loaderId };
    },
    'Page.createIsolatedWorld': () => ({ executionContextId: 9 }),
    'Runtime.evaluate': () => ({ result: { value: {} } }),
    'Accessibility.getFullAXTree': () => ({ nodes: TREE }),
    'DOM.describeNode': ({ backendNodeId }) => ({ node: ELEMENTS[backendNodeId] ?? { nodeName: 'BUTTON', attributes: [] } }),
    'DOM.getBoxModel': () => ({ model: { border: [100, 200, 180, 200, 180, 240, 100, 240] } }),
    'Page.captureScreenshot': () => ({ data: btoa('still') }),
    'Page.getLayoutMetrics': () => metrics,
  };
  // The offscreen core and the agent's tab, as `browser_look align` and `view` reach them (service-worker.js): what
  // each was asked, and what it answers (as each test says).
  const core = { asked: [], answer: () => ({}) };
  // Where the tab is scrolled and zoomed, as each test says.
  let metrics = { cssLayoutViewport: { pageX: 0, pageY: 0, clientWidth: 800, clientHeight: 600 }, cssVisualViewport: { offsetX: 0, offsetY: 0, scale: 1 } };
  const page = { asked: [], answer: () => undefined };
  let visibleCaptures = 0;
  globalThis.self = { location: { origin: 'chrome-extension://ext' } };
  globalThis.WebSocket = class { static OPEN = 1; close() {} };
  globalThis.createImageBitmap = async () => ({ close() {} });
  globalThis.OffscreenCanvas = class { getContext() { return { drawImage() {} }; } async convertToBlob() { return new Blob(['x']); } };
  const tabs = { created: 0, removed: [] };
  /** What Chrome shows outside the panel: the toolbar badge and standalone approval popup windows. No notifications. */
  const shown = { badge: '', badgeBg: '', badgeFg: '', popups: [], popupsClosed: [], popupsFocused: [] };
  let nextWinId = 90;
  const panel = { windows: [], opened: [], closed: [], openRejects: false };
  globalThis.chrome = {
    runtime: {
      id: 'ext', lastError: undefined, onMessage: event('message'), onConnect: event('connect'), onInstalled: event('installed'), onStartup: event('startup'),
      getURL: (file) => `chrome-extension://ext/${file}`, getManifest: () => MANIFEST,
      async sendMessage(msg) {
        if (msg?.target !== 'impeccable-offscreen') return undefined;
        if (msg.action === 'ping') return { ok: true, ready: true };
        core.asked.push(msg);
        return core.answer(msg);
      },
      // Whether the side panel is open: as each test says (number = window-wide, or { windowId, tabId }).
      async getContexts({ contextTypes }) {
        return contextTypes.includes('SIDE_PANEL')
          ? panel.windows.map((entry) => (typeof entry === 'number' ? { contextType: 'SIDE_PANEL', windowId: entry } : { contextType: 'SIDE_PANEL', ...entry }))
          : [];
      },
      connectNative(name) {
        assert.equal(name, 'style.impeccable.browser');
        const port = {
          onMessage: { addListener(fn) { toExtension = fn; } },
          onDisconnect: { addListener(fn) { hostGone = fn; } },
          postMessage(message) { posted.push(message); },
        };
        ports.push(port);
        return port;
      },
    },
    alarms: { create() {}, onAlarm: event('alarm') },
    action: {
      async setPopup() {},
      async setBadgeText({ text }) { shown.badge = text; },
      async setBadgeBackgroundColor({ color }) { shown.badgeBg = color; },
      async setBadgeTextColor({ color }) { shown.badgeFg = color; },
      async setTitle() {},
    },
    debugger: {
      onEvent: event('debugger-event'), onDetach: event('detach'), async attach() {}, async detach() {},
      async sendCommand(_target, method, params) { sent.push(method); args.push(params); return (answers[method] ?? (() => ({})))(params); },
    },
    storage: { session: area(), local: area(), sync: { async get(defaults) { return defaults; } }, onChanged: event('storage-changed') },
    tabs: {
      onRemoved: event('removed'), onReplaced: event('replaced'), onCreated: event('created'), onUpdated: event('updated'), async query({ active }) { return active ? [{ id: 3, windowId: 1 }] : []; },
      async sendMessage(tabId, msg) { page.asked.push([tabId, msg]); return page.answer(msg); },
      async captureVisibleTab() { visibleCaptures += 1; return 'data:image/png;base64,'; },
      async create() { tabs.created += 1; return { id: 11, windowId: 1 }; }, async get() { return { id: 11, windowId: 1, width: 800, height: 600, active: true, title: 'Issues' }; },
      async group() { return 5; }, async remove(id) { tabs.removed.push(id); }, async update() {},
    },
    tabGroups: { async update() {}, async get() { return { title: 'Impeccable · Claude Code' }; } },
    windows: {
      onRemoved: event('window-removed'),
      async get() { return { focused: true, state: 'normal', left: 100, top: 80, width: 1400, height: 900 }; },
      async getLastFocused() { return { id: 7 }; },
      async create(opts) { const id = ++nextWinId; shown.popups.push({ id, ...opts }); return { id }; },
      async remove(id) { shown.popupsClosed.push(id); for (const fn of listeners['window-removed']) fn(id); },
      async update(id, opts) { shown.popupsFocused.push({ id, ...opts }); return { id }; },
    },
    sidePanel: {
      async open({ tabId, windowId }) {
        if (panel.openRejects) throw new Error('sidePanel.open() may only be called in response to a user gesture.');
        panel.opened.push(tabId ?? windowId);
      },
      async close({ tabId, windowId }) { panel.closed.push(tabId ?? windowId); },
      async setPanelBehavior() {},
      async setOptions() {},
    },
    offscreen: { async createDocument() {} },
    webNavigation: { frames: [{ frameId: 0, parentFrameId: -1 }], async getAllFrames() { return this.frames; } },
    scripting: { async executeScript({ func }) { if (func?.name === 'coverEchoes') return [{ frameId: 0, result: { covered: 0, bare: 0, learned: [] } }]; return ['coverSecrets', 'coverHolds', 'blankFields'].includes(func?.name) ? [{ frameId: 0, result: 0 }] : []; } },
    declarativeNetRequest: { rules: [], async getSessionRules() { return this.rules; }, async updateSessionRules({ removeRuleIds = [], addRules = [] }) { this.rules = [...this.rules.filter((r) => !removeRuleIds.includes(r.id)), ...addRules]; } },
  };
  const loaded = (async () => {
    await import('../extension/walks/worker.js');
    // The detector's worker beside it, as Chrome's background loads both (chrome-worker.js): the agent's align and view.
    await import('../extension/background/service-worker.js');
    const store = await import('../extension/walks/store.js');
    await store.ready;
    return { ...store, driver: await import('../extension/walks/driver.js') };
  })();
  after(async () => { const { driver } = await loaded; await driver.ops.close(); });

  const turn = () => new Promise((resolve) => setTimeout(resolve, 5));
  async function until(test, what) {
    for (let n = 0; n < 400; n++) { if (test()) return; await turn(); }
    assert.fail(`never: ${what}`);
  }
  let nextId = 0;
  /** One call as the relay sends it; resolves to the extension's answer. */
  function call(tool, args = {}, agent = 'claude-code') {
    const id = (nextId += 1);
    toExtension({ id, agent, tool, arguments: args });
    return (async () => { await until(() => posted.some((m) => m.id === id), `an answer to ${tool}`); return posted.find((m) => m.id === id).result; })();
  }
  /** The person presses a button in the side panel. */
  const press = (control) => new Promise((resolve) => {
    for (const listener of listeners.message) listener({ control }, { id: 'ext', origin: 'chrome-extension://ext', url: 'chrome-extension://ext/walks/panel/panel.html' }, resolve);
  });
  const said = (result) => result.content.map((c) => c.text ?? '').join('\n');

  it('connects to the CLI’s host as the worker starts', async () => {
    await loaded;
    assert.equal(ports.length, 1);
  });

  it('asks the person in the side panel before a site, opens nothing on Not now, and refuses our own pages unasked', async () => {
    const { current } = await loaded;
    const own = await call('browser_open', { url: 'https://app.impeccable.style/app/acme' });
    assert.equal(own.isError, true);
    assert.equal(current().ask, null, 'our own page is never asked about');
    const asked = call('browser_open', { url: 'https://linear.app/acme' });
    await until(() => current().ask?.kind === 'site', 'the question');
    assert.deepEqual([current().state, current().ask.what, current().who.name, tabs.created], ['waiting', 'linear.app', 'Claude Code', 0]);
    // Seen while the person is elsewhere: a mark on the icon until it's answered, and no Chrome notification.
    assert.equal(shown.badge, '?');
    // A Yes isn't one of a site question's answers: nothing opens on it.
    assert.deepEqual(await press('yes'), { ok: false });
    assert.deepEqual(await press('no'), { ok: true });
    const result = await asked;
    assert.equal(shown.badge, '');
    assert.equal(result.isError, true);
    assert.match(said(result), /didn’t allow linear\.app/);
    assert.equal(tabs.created, 0);
  });

  // A waiting journey's question in the side panel only offers one: the agent's own browser_open takes the browser.
  it('takes the browser from a waiting journey’s question for the agent’s own, and keeps the agent’s question', async () => {
    const { current } = await loaded;
    const { askJourney } = await import('../extension/walks/control.js');
    const journey = askJourney('https://github.com', 'Your agent');
    await until(() => current().ask?.what === 'github.com', 'the journey’s question');
    const opened = call('browser_open', { url: 'https://linear.app/acme' });
    assert.equal(await journey, 'void');
    await until(() => current().ask?.what === 'linear.app', 'the agent’s question');
    await turn();
    assert.deepEqual([current().state, current().who.name, current().ask?.what], ['waiting', 'Claude Code', 'linear.app']);
    assert.deepEqual(await press('no'), { ok: true });
    assert.equal((await opened).isError, true);
  });

  it('opens the tab on Always allow and answers with the tree, each control by ref and no secret field’s value', async () => {
    const { current } = await loaded;
    const opened = call('browser_open', { url: 'https://linear.app/acme' });
    await until(() => current().ask?.kind === 'site', 'the question');
    assert.deepEqual(await press('always'), { ok: true });
    const result = await opened;
    const tree = said(result);
    assert.equal(result.isError, undefined, tree);
    assert.match(tree, /heading "Active issues"/);
    assert.match(tree, /button "New issue" \[40\]/);
    assert.doesNotMatch(tree, /hunter22|918273|4242/);
    assert.match(tree, /textbox \(may hold a password, card or code: not read\) \[60\]/, 'the code box by its role only');
    assert.match(tree, /textbox \(may hold a password, card or code: not read\) \[80\]/, 'the card field by its role only');
    assert.deepEqual([tabs.created, current().state, current().agent], [1, 'walking', true]);
    assert.deepEqual((await chrome.storage.local.get('agentSites')).agentSites, ['https://linear.app']);
  });

  it('clicks a control by its ref at its middle, and tells the panel’s live log', async () => {
    const { current } = await loaded;
    const at = sent.length;
    const result = await call('browser_act', { op: 'click', ref: 40 });
    assert.equal(result.isError, undefined, said(result));
    const presses = args.slice(at).filter((p, i) => sent[at + i] === 'Input.dispatchMouseEvent' && p.type === 'mousePressed');
    assert.deepEqual(presses.map((p) => [p.x, p.y]), [[140, 220]]);
    assert.deepEqual(current().steps.map((s) => s.did), ['Opened linear.app/acme', 'Clicked “New issue”']);
  });

  it('takes a screenshot only when asked, as an image', async () => {
    const result = await call('browser_look', { kind: 'screenshot' });
    assert.equal(result.content[0].type, 'image');
    assert.equal(result.content[0].mimeType, 'image/jpeg');
  });

  it('refuses plainly when the accessibility tree cannot be read instead of showing an empty page', async () => {
    const prevTree = answers['Accessibility.getFullAXTree'];
    answers['Accessibility.getFullAXTree'] = () => ({ nodes: [] });
    try {
      const result = await call('browser_look', { kind: 'tree' });
      assert.equal(result.isError, true);
      assert.match(said(result), /accessibility tree could not be read/);
    } finally {
      answers['Accessibility.getFullAXTree'] = prevTree;
    }
  });

  it('measures alignment on its own tab, as compact JSON: twenty findings at most, then counts', async () => {
    const finding = (n, check) => ({
      instrument: 'align', check, severity: 'warn', summary: `Move .b${n} 2px left`, group: `g${n}`, why: 'stacked with two others',
      measure: { value: -2, unit: 'px', window: [0.5, 4] }, fix: { selector: `.b${n}`, px: 2, direction: 'left' },
      crop: { rect: { x: 0, y: 0, w: 300, h: 160 }, scale: 2 }, marks: [{ x: 1 }],
      subject: { selector: `.b${n}`, label: 'Plans', kind: 'text', rect: { x: 102, y: 120, w: 220, h: 40 }, at: 102, measured_by: 'glyph ink' },
      anchor: { selector: '.a', label: 'Pricing', kind: 'text', rect: { x: 100, y: 60, w: 220, h: 40 }, at: 100, measured_by: 'glyph ink' },
    });
    const findings = [...Array.from({ length: 22 }, (_, n) => finding(n, 'align.left')), finding(22, 'align.top'), finding(23, 'align.top')];
    page.answer = (msg) => (msg.action === 'measure' && msg.instrument === 'align' ? { measurement: { schema: 1, instrument: 'align', target: {}, devicePixelRatio: 2, findings, stats: { considered: [] } } } : undefined);
    const at = page.asked.length;
    const result = await call('browser_look', { kind: 'align' });
    assert.equal(result.isError, undefined, said(result));
    assert.deepEqual(page.asked.slice(at).map(([tab, msg]) => [tab, msg.action]), [[11, 'measure']], 'the agent’s tab, no other');
    const answer = JSON.parse(said(result));
    assert.equal(answer.findings.length, 20);
    assert.deepEqual(answer.more, { 'align.left': 2, 'align.top': 2 });
    assert.deepEqual(answer.findings[0], {
      check: 'align.left', summary: 'Move .b0 2px left', fix: { px: 2, direction: 'left' },
      subject: { selector: '.b0', label: 'Plans' }, anchor: { selector: '.a', label: 'Pricing' }, why: 'stacked with two others',
    });
    assert.ok(said(result).length < 4500, `compact: ${said(result).length} chars`);
  });

  it('measures nothing on a page it can’t check, as it pictures nothing there', async () => {
    const { driver } = await loaded;
    page.answer = (msg) => (msg.action === 'measure' ? { measurement: { schema: 1, findings: [] } } : undefined);
    const at = page.asked.length;
    driver.walk.lost = true;
    try {
      for (const args of [{ kind: 'screenshot' }, { kind: 'align' }, { kind: 'view', view: 'boxes' }]) {
        assert.equal((await call('browser_look', args)).isError, true, args.kind);
      }
    } finally {
      driver.walk.lost = false;
    }
    assert.deepEqual(page.asked.slice(at), [], 'the tab was not asked');
    page.answer = () => undefined;
  });

  it('keeps the align answer small whatever the page names its elements', async () => {
    const { alignAnswer } = await import('../extension/walks/agent.js');
    const long = `.${'x'.repeat(1_000_000)}`;
    const f = { check: 'align.left', summary: `Move ${long} 2px left`, why: 'stacked', fix: { px: 2, direction: 'left' }, subject: { selector: long, label: long }, anchor: { selector: long, label: 'Pricing' } };
    const answer = alignAnswer({ schema: 1, findings: Array.from({ length: 30 }, () => f) });
    assert.ok(JSON.stringify(answer).length < 9_000, `${JSON.stringify(answer).length} chars`);
    // A selector is never cut: one too long to show is counted, not shown broken.
    assert.ok(answer.findings.every((x) => !x.subject.selector.includes('…') && !x.anchor.selector.includes('…')));
    const ok = { ...f, subject: { selector: '.b', label: 'Plans' }, anchor: { selector: '.a', label: 'Pricing' } };
    assert.deepEqual(alignAnswer({ schema: 1, findings: [f, ok] }).findings.map((x) => x.subject.selector), ['.b']);
    assert.equal(answer.findings.length + answer.more['align.left'], 30, 'every finding shown or counted');
  });

  // Edge 2 of the approved design (Loop answer 01a234ac): a page past the capture's caps is a plain refusal.
  it('refuses plainly a page it couldn’t capture', async () => {
    for (const error of ['page has more than 30000 elements', 'snapshot is 50331649 bytes (limit 50331648)']) {
      page.answer = (msg) => (msg.action === 'measure' || msg.action === 'layout' ? { error } : undefined);
      for (const args of [{ kind: 'align' }, { kind: 'view', view: 'boxes' }]) {
        const result = await call('browser_look', args);
        assert.deepEqual([result.isError, said(result)], [true, 'Couldn’t measure this page.'], `${args.kind}: ${error}`);
      }
    }
    page.answer = () => undefined;
  });

  it('draws a view over its own covered screenshot, never Chrome’s capture of the tab in front', async () => {
    core.answer = (msg) => (msg.action === 'view' ? { data: btoa('drawn'), width: 800, height: 600 } : {});
    page.answer = (msg) => (msg.action === 'layout' ? { ok: true, at: { x: 0, y: 0, w: 800, h: 600 } } : undefined);
    for (const view of ['squint', 'notan', 'weight', 'guides', 'boxes', 'gaps']) {
      const [shots, asked, tabAsked] = [sent.filter((m) => m === 'Page.captureScreenshot').length, core.asked.length, page.asked.length];
      const result = await call('browser_look', { kind: 'view', view });
      assert.deepEqual(result.content, [{ type: 'image', data: btoa('drawn'), mimeType: 'image/jpeg' }], view);
      assert.equal(sent.filter((m) => m === 'Page.captureScreenshot').length, shots + 1, `${view}: the agent’s own screenshot`);
      const [drawing] = core.asked.slice(asked);
      assert.deepEqual([drawing.action, drawing.kind, drawing.dataUrl], ['view', view, `data:image/png;base64,${btoa('still')}`]);
      // A layout view draws over the capture its own tab parked, under the id the core is asked for.
      const parked = page.asked.slice(tabAsked).filter(([, msg]) => msg.action === 'layout');
      if (['guides', 'boxes', 'gaps'].includes(view)) assert.deepEqual(parked.map(([tab, msg]) => [tab, msg.id]), [[11, drawing.id]]);
      else assert.deepEqual([parked.length, drawing.id], [0, null]);
    }
    assert.equal(visibleCaptures, 0);
    // Gray and mirror stay the CLI's alone (REN-2750).
    for (const view of ['gray', 'mirror', 'guides-hairlines']) assert.equal((await call('browser_look', { kind: 'view', view })).isError, true, view);
    // The page scrolled between the picture and its capture: no drawing of one over the other.
    page.answer = (msg) => (msg.action === 'layout' ? { ok: true, at: { x: 0, y: 120, w: 800, h: 600 } } : undefined);
    const moved = await call('browser_look', { kind: 'view', view: 'guides' });
    assert.deepEqual([moved.isError, said(moved)], [true, 'The page moved while it was measured. Look again once it is still.']);
    // Pinch-zoomed: a layout view can't place its marks; a pixel view still draws the picture.
    page.answer = (msg) => (msg.action === 'layout' ? { ok: true, at: { x: 0, y: 0, w: 800, h: 600 } } : undefined);
    const plain = metrics;
    metrics = { ...plain, cssVisualViewport: { offsetX: 40, offsetY: 0, scale: 2 } };
    const zoomed = await call('browser_look', { kind: 'view', view: 'boxes' });
    assert.deepEqual([zoomed.isError, said(zoomed)], [true, 'The page is zoomed in. Views need it at its own size.']);
    assert.equal((await call('browser_look', { kind: 'view', view: 'squint' })).isError, undefined);
    metrics = plain;
    core.answer = () => ({});
    page.answer = () => undefined;
  });

  it('asks again for another site, and goes there once allowed for this session alone', async () => {
    const { current } = await loaded;
    const going = call('browser_act', { op: 'goto', url: 'https://github.com/acme' });
    await until(() => current().ask?.kind === 'site', 'the question');
    assert.equal(current().ask.what, 'github.com');
    assert.deepEqual(await press('once'), { ok: true });
    const result = await going;
    assert.equal(result.isError, undefined, said(result));
    assert.equal(url, 'https://github.com/acme');
    assert.deepEqual((await chrome.storage.local.get('agentSites')).agentSites, ['https://linear.app']);
  });

  // Where one click grants an app access beyond the page: the agent never, even on a site it may use.
  it('refuses OAuth and app-install consent pages on an allowed site, by address and by a move there', async () => {
    const { driver } = await loaded;
    for (const url of ['https://github.com/login/oauth/authorize?client_id=x', 'https://github.com/apps/impeccable/installations/new', 'https://github.com/organizations/acme/settings/installations/12', 'https://accounts.google.com/o/oauth2/v2/auth?client_id=x']) {
      const result = await call('browser_act', { op: 'goto', url });
      assert.equal(result.isError, true, url);
      assert.match(said(result), /grants an app access/);
    }
    // A page that sends the tab there itself, on a site the agent may use: the guard aborts the document.
    assert.equal(driver.walk.allowed.includes('https://github.com'), true);
    const at = sent.length;
    const ask = (requestId, to) => fire('Fetch.requestPaused', { requestId, resourceType: 'Document', frameId: 'main', request: { url: to, method: 'GET' } });
    ask('consent', 'https://github.com/settings/installations/1');
    ask('issues', 'https://github.com/acme/issues');
    await until(() => sent.slice(at).filter((m) => m.startsWith('Fetch.')).length >= 2, 'both answered');
    const answered = Object.fromEntries(args.slice(at).map((p, i) => [p?.requestId, sent[at + i]]).filter(([id]) => id));
    assert.deepEqual([answered.consent, answered.issues], ['Fetch.failRequest', 'Fetch.continueRequest']);
  });

  it('goes to another always-allowed site with no question', async () => {
    const { current } = await loaded;
    await chrome.storage.local.set({ agentSites: ['https://linear.app', 'https://figma.com'] });
    const result = await call('browser_act', { op: 'goto', url: 'https://figma.com/file/x' });
    assert.equal(result.isError, undefined, said(result));
    assert.equal(current().ask, null);
    assert.equal(url, 'https://figma.com/file/x');
  });

  // Greptile on #1932: an Always allow read the whole list, then wrote it back with its site, so a Remove saved in
  // between came back. Every change goes through one writer, each reading the list as the one before it left it.
  it('keeps a Remove made while an Always allow is being saved, and the Always allow too', async () => {
    await loaded;
    const { addSite, removeSite } = await import('../extension/walks/agent.js');
    await chrome.storage.local.set({ agentSites: ['https://linear.app', 'https://figma.com'] });
    const { get } = chrome.storage.local;
    let release = null;
    let held = true;
    chrome.storage.local.get = async (key) => {
      if (held) { held = false; await new Promise((resolve) => { release = resolve; }); }
      return get.call(chrome.storage.local, key);
    };
    try {
      const adding = addSite('https://notion.so');
      const removing = removeSite('https://figma.com');
      await until(() => release, 'the Always allow reading the list');
      release();
      await Promise.all([adding, removing]);
      assert.deepEqual((await get.call(chrome.storage.local, 'agentSites')).agentSites, ['https://linear.app', 'https://notion.so']);
    } finally {
      chrome.storage.local.get = get;
      await chrome.storage.local.set({ agentSites: ['https://linear.app', 'https://figma.com'] });
    }
  });

  it('ends a session using a site the person takes out of Always allow', async () => {
    const { driver } = await loaded;
    assert.ok(driver.walk?.agent);
    const before = (await chrome.storage.local.get('agentSites')).agentSites;
    await chrome.storage.local.set({ agentSites: [] });
    for (const listener of listeners['storage-changed']) listener({ agentSites: { oldValue: before, newValue: [] } }, 'local');
    await until(() => !driver.walk, 'the walk to end');
    // Put back for what follows.
    await chrome.storage.local.set({ agentSites: ['https://linear.app'] });
  });

  it('forgets an Allow once when the session ends', async () => {
    const { current } = await loaded;
    assert.equal(said(await call('browser_end')), 'Ended. The tab is the person’s again.');
    const asked = call('browser_open', { url: 'https://github.com/acme' });
    await until(() => current().ask?.kind === 'site', 'the question again');
    assert.deepEqual(await press('once'), { ok: true });
    assert.equal((await asked).isError, undefined);
  });

  it('ends on the person’s Stop: the debugger leaves, the agent is refused until it goes, and its next start is asked even on an always-allowed site', async () => {
    const { current, driver } = await loaded;
    assert.deepEqual(await press('stop'), { ok: true });
    await until(() => !driver.walk, 'the walk to end');
    assert.equal(current().agent, false, 'no stopped screen left behind');
    const refused = await call('browser_look', { kind: 'tree' });
    assert.equal(refused.isError, true);
    assert.match(said(refused), /stopped/);
    toExtension({ type: 'agent-gone' });
    await turn();
    const again = call('browser_open', { url: 'https://linear.app/acme' });
    await until(() => current().ask?.kind === 'site', 'the question after a Stop');
    assert.deepEqual(await press('once'), { ok: true });
    const reopened = await again;
    assert.equal(reopened.isError, undefined, said(reopened));
  });

  it('ends when the host goes away', async () => {
    const { driver } = await loaded;
    assert.ok(driver.walk?.agent);
    hostGone();
    await until(() => !driver.walk, 'the walk to end');
  });

  it('keeps a Stop the agent leaves during: its next start is still asked', async () => {
    const { current, driver } = await loaded;
    // The host went in the test above: the next minute's alarm connects again.
    for (const listener of listeners.alarm) listener({ name: 'agent-host' });
    assert.equal(ports.length, 2);
    // Always allowed, and nothing since asked for a fresh Allow: it opens unasked.
    const opening = await call('browser_open', { url: 'https://linear.app/acme' });
    assert.equal(opening.isError, undefined, said(opening));
    const stopping = press('stop');
    toExtension({ type: 'agent-gone' });
    await stopping;
    await until(() => !driver.walk, 'the walk to end');
    const again = call('browser_open', { url: 'https://linear.app/acme' });
    await until(() => current().ask?.kind === 'site', 'the question after a Stop it left during');
    await press('no');
    await again;
    toExtension({ type: 'agent-gone' });
  });

  // An agent's run leaves the side panel as it found it (the decider, 18 Nov): no done screen, nothing left behind.
  it('leaves the side panel as it found it when the session ends: closed again, or back at its default view', async () => {
    const { current } = await loaded;
    const empty = (await import('../extension/walks/view.js')).emptyView(false);
    /** One session on linear.app: allowed once if the person is asked. */
    const session = async () => {
      const opening = call('browser_open', { url: 'https://linear.app/acme' });
      await until(() => current().ask?.kind === 'site' || current().state === 'walking', 'asked or open');
      if (current().ask) await press('once');
      assert.equal((await opening).isError, undefined);
      assert.equal((await call('browser_end')).isError, undefined);
    };
    // Closed in the agent's window when the session began (open only in another): opened for the run there, and
    // closed at its end.
    panel.windows = [2];
    let [opens, closes] = [panel.opened.length, panel.closed.length];
    await session();
    assert.deepEqual([panel.opened.slice(opens), panel.closed.slice(closes), current()], [[3], [3], empty]);
    // Open there when it began: neither opened nor closed, and back at its default view.
    panel.windows = [1];
    [opens, closes] = [panel.opened.length, panel.closed.length];
    await session();
    assert.deepEqual([panel.opened.slice(opens), panel.closed.slice(closes), current()], [[], [], empty]);
    panel.windows = [];
    toExtension({ type: 'agent-gone' });
  });

  // Through the driver, not the guard alone: an agent's session opens our staging app, and the guard holds its
  // refused pages there, as a held request and as a move the agent asks for.
  it('drives our staging app through the driver, and holds its refused pages there', async () => {
    const { current } = await loaded;
    const opening = call('browser_open', { url: 'https://app.impeccable-staging.style/app/acme' });
    await until(() => current().ask?.kind === 'site', 'the question');
    assert.equal(current().ask.what, 'app.impeccable-staging.style');
    await press('once');
    const opened = await opening;
    assert.equal(opened.isError, undefined, said(opened));
    const at = sent.length;
    const ask = (requestId, path, method = 'GET') => fire('Fetch.requestPaused', { requestId, resourceType: 'Document', frameId: 'main', request: { url: `https://app.impeccable-staging.style${path}`, method } });
    ask('account', '/app/-/account');
    ask('runs', '/app/acme/runs');
    ask('lock', '/app/acme/apps/web?/lock', 'POST');
    await until(() => sent.slice(at).filter((m) => m.startsWith('Fetch.')).length >= 3, 'all three answered');
    const answered = Object.fromEntries(args.slice(at).map((p, i) => [p?.requestId, sent[at + i]]).filter(([id]) => id));
    assert.deepEqual([answered.account, answered.runs, answered.lock], ['Fetch.failRequest', 'Fetch.continueRequest', 'Fetch.failRequest']);
    const refused = await call('browser_act', { op: 'goto', url: 'https://app.impeccable-staging.style/app/-/account' });
    assert.equal(refused.isError, true);
    // What the Fetch hold doesn't see (a frame in its own process, a worker, a popup) meets Chrome's own rules for the
    // same pages while the session lasts: the refused ones for every method, the look-only ones for writes.
    const staging = () => chrome.declarativeNetRequest.rules.filter((r) => r.id >= 20550);
    await until(() => staging().length > 0, 'the staging rules');
    // A host written with its trailing dot is the same host: the rules hold it too.
    assert.ok(staging().some((r) => new RegExp(r.condition.regexFilter, 'i').test('https://app.impeccable-staging.style./app/-/account')));
    const caught = (url, method) => staging().some((r) => new RegExp(r.condition.regexFilter, 'i').test(url) && (!r.condition.requestMethods || r.condition.requestMethods.includes(method)));
    assert.deepEqual([caught('https://app.impeccable-staging.style/app/acme/api/setup-token', 'get'), caught('https://app.impeccable-staging.style/app/acme/runs', 'post'),
      caught('https://app.impeccable-staging.style/app/acme/apps/web?/lock', 'post'), caught('https://app.impeccable-staging.style/app/acme/apps/web', 'get'),
      staging().some((r) => r.condition.tabIds && r.condition.resourceTypes.includes('main_frame'))], [true, false, true, false, false]);
    await call('browser_end');
    await until(() => staging().length === 0, 'the staging rules to go');
    toExtension({ type: 'agent-gone' });
  });

  // A server's walk names its ops in JSON: none can make itself the agent's, and be asked nothing before a submit.
  it('never takes an agent walk from a socket message', async () => {
    const { driver } = await loaded;
    // As a new hand-off does: the person's Stop above held this worker's walks.
    (await import('../extension/walks/control.js')).rearm();
    await driver.ops.open({ url: 'http://localhost:3000/', name: 'Mira', agent: true });
    assert.equal(driver.walk.agent, false);
    await assert.rejects(() => driver.ops.hear({ what: 'console' }), { name: 'NotSupported' });
    await assert.rejects(() => driver.ops.hear({ what: 'network' }), { name: 'NotSupported' });
    await driver.ops.close();
  });

  it('captures redacted console errors and failed network requests, and supports hover and drag in browser_act', async () => {
    const { current } = await loaded;
    const opening = call('browser_open', { url: 'http://app.localhost:5173/dashboard' });
    await until(() => current().ask?.kind === 'site', 'site ask on app.localhost');
    assert.equal(current().ask.what, 'app.localhost:5173');
    await press('once');
    const opened = await opening;
    assert.equal(opened.isError, undefined, said(opened));

    // Register allowed default page context + disallowed cross-origin and isolated contexts.
    fire('Runtime.executionContextCreated', { context: { id: 1, origin: 'http://app.localhost:5173', auxData: { isDefault: true } } });
    fire('Runtime.executionContextCreated', { context: { id: 2, origin: 'https://other.example', auxData: { isDefault: true } } });
    fire('Runtime.executionContextCreated', { context: { id: 3, origin: 'http://app.localhost:5173', auxData: { isDefault: false } } });

    // Console events: non-error log & cross-origin/isolated errors are ignored; allowed errors/exceptions are redacted.
    fire('Runtime.consoleAPICalled', { type: 'log', executionContextId: 1, args: [{ type: 'string', value: 'ignored info' }] });
    fire('Runtime.consoleAPICalled', { type: 'error', executionContextId: 2, args: [{ type: 'string', value: 'cross-origin secret' }] });
    fire('Runtime.consoleAPICalled', { type: 'error', executionContextId: 3, args: [{ type: 'string', value: 'isolated world' }] });
    fire('Runtime.consoleAPICalled', {
      type: 'error',
      executionContextId: 1,
      args: [{ type: 'string', value: 'API call failed Bearer supersecrettoken https://api.test/v1/x?token=xyz' }, { type: 'object', subtype: 'node' }],
      stackTrace: { callFrames: [{ url: 'http://app.localhost:5173/app.js?bust=1', lineNumber: 41 }] },
    });
    fire('Runtime.exceptionThrown', {
      exceptionDetails: {
        executionContextId: 1,
        text: 'Uncaught',
        exception: { description: 'TypeError: password=hunter22 undefined\n  at foo' },
        url: 'http://app.localhost:5173/main.js?v=2',
        lineNumber: 9,
      },
    });

    // Network events: 200, canceled, and orphan responses with no captured request (e.g. started during sign-in or sealed) are ignored.
    fire('Network.responseReceived', { requestId: 'r-orphan-signin', type: 'Fetch', response: { status: 401, statusText: 'Unauthorized', url: 'http://app.localhost:5173/api/signin-leaked' } });
    fire('Network.requestWillBeSent', { requestId: 'r-ok', loaderId: 'l1', type: 'Fetch', request: { method: 'GET', url: 'http://app.localhost:5173/ok' } });
    fire('Network.responseReceived', { requestId: 'r-ok', type: 'Fetch', response: { status: 200, statusText: 'OK', url: 'http://app.localhost:5173/ok' } });
    fire('Network.loadingFinished', { requestId: 'r-ok' });
    fire('Network.requestWillBeSent', { requestId: 'r-500', loaderId: 'l1', type: 'Fetch', request: { method: 'POST', url: 'http://app.localhost:5173/api/save?token=abc' } });
    fire('Network.responseReceived', { requestId: 'r-500', type: 'Fetch', response: { status: 500, statusText: 'Server Error', url: 'http://app.localhost:5173/api/save?token=abc' } });
    fire('Network.loadingFinished', { requestId: 'r-500' });
    fire('Network.requestWillBeSent', { requestId: 'r-cancel', loaderId: 'l1', type: 'Fetch', request: { method: 'GET', url: 'http://app.localhost:5173/aborted' } });
    fire('Network.loadingFailed', { requestId: 'r-cancel', type: 'Fetch', canceled: true, errorText: 'net::ERR_ABORTED' });
    fire('Network.requestWillBeSent', { requestId: 'r-fail', loaderId: 'l1', type: 'XHR', request: { method: 'GET', url: 'https://cdn.example/data?api_key=secret#frag' } });
    fire('Network.loadingFailed', { requestId: 'r-fail', type: 'XHR', canceled: false, errorText: 'net::ERR_CONNECTION_REFUSED' });

    const consoleRes = await call('browser_look', { kind: 'console' });
    assert.equal(consoleRes.isError, undefined, said(consoleRes));
    const consoleData = JSON.parse(said(consoleRes));
    assert.equal(consoleData.kind, 'console');
    assert.equal(consoleData.entries.length, 2);
    assert.ok(!JSON.stringify(consoleData).includes('supersecrettoken'));
    assert.ok(!JSON.stringify(consoleData).includes('token=xyz'));
    assert.ok(!JSON.stringify(consoleData).includes('hunter22'));
    assert.ok(!JSON.stringify(consoleData).includes('cross-origin'));
    assert.equal(consoleData.entries[0].url, 'http://app.localhost:5173/app.js');
    assert.equal(consoleData.entries[0].line, 42);
    assert.equal(consoleData.entries[1].kind, 'exception');

    const netRes = await call('browser_look', { kind: 'network' });
    assert.equal(netRes.isError, undefined, said(netRes));
    const netData = JSON.parse(said(netRes));
    assert.equal(netData.kind, 'network');
    assert.equal(netData.entries.length, 2);
    assert.deepEqual(netData.entries[0], { method: 'POST', url: 'http://app.localhost:5173/api/save', status: 500, statusText: 'Server Error', type: 'Fetch' });
    assert.deepEqual(netData.entries[1], { method: 'GET', url: 'https://cdn.example/data', status: null, type: 'XHR', error: 'net::ERR_CONNECTION_REFUSED' });

    // Hover dispatches mouseMoved at the ref's midpoint (box [100, 200, 180, 200, 180, 240, 100, 240] -> 140, 220).
    const beforeHover = sent.length;
    const hovered = await call('browser_act', { op: 'hover', ref: 40 });
    assert.equal(hovered.isError, undefined, said(hovered));
    const hoverEvents = args.slice(beforeHover).filter((_, i) => sent[beforeHover + i] === 'Input.dispatchMouseEvent');
    assert.equal(hoverEvents.length, 1);
    assert.deepEqual([hoverEvents[0].type, hoverEvents[0].x, hoverEvents[0].y, hoverEvents[0].buttons], ['mouseMoved', 140, 220, 0]);

    // Drag moves to start, presses left button, steps smoothly with buttons=1, and releases at destination.
    const beforeDrag = sent.length;
    const dragged = await call('browser_act', { op: 'drag', x: 10, y: 20, toX: 130, toY: 140 });
    assert.equal(dragged.isError, undefined, said(dragged));
    const dragEvents = args.slice(beforeDrag).filter((_, i) => sent[beforeDrag + i] === 'Input.dispatchMouseEvent');
    assert.equal(dragEvents[0].type, 'mouseMoved');
    assert.equal(dragEvents[1].type, 'mousePressed');
    assert.equal(dragEvents.at(-1).type, 'mouseReleased');
    const midMoves = dragEvents.slice(2, -1);
    assert.equal(midMoves.length, 6);
    assert.ok(midMoves.every((e) => e.type === 'mouseMoved' && e.button === 'left' && e.buttons === 1));
    assert.deepEqual([midMoves.at(-1).x, midMoves.at(-1).y], [130, 140]);

    // Missing drag destination fails cleanly without pressing the mouse button.
    const beforeBadDrag = sent.length;
    const badDrag = await call('browser_act', { op: 'drag', x: 10, y: 20 });
    assert.equal(badDrag.isError, true);
    assert.equal(sent.slice(beforeBadDrag).filter((m) => m === 'Input.dispatchMouseEvent').length, 0);

    // Drag with ref + toRef resolves both endpoints after scrolling toRef into view (never stale pre-scroll coords),
    // and refuses cleanly when scrolling toRef pushes the start ref out of the viewport.
    const prevBox = answers['DOM.getBoxModel'];
    const prevScroll = answers['DOM.scrollIntoViewIfNeeded'];
    try {
      let scrolledY = 0;
      answers['DOM.scrollIntoViewIfNeeded'] = ({ backendNodeId }) => {
        if (backendNodeId === 60) scrolledY = 120;
        return {};
      };
      answers['DOM.getBoxModel'] = ({ backendNodeId }) => {
        if (backendNodeId === 40) {
          const y = 200 - scrolledY;
          return { model: { border: [100, y, 180, y, 180, y + 40, 100, y + 40] } };
        }
        const y = 620 - scrolledY;
        return { model: { border: [300, y, 380, y, 380, y + 40, 300, y + 40] } };
      };
      const beforeRefDrag = sent.length;
      const refDragged = await call('browser_act', { op: 'drag', ref: 40, toRef: 60 });
      assert.equal(refDragged.isError, undefined, said(refDragged));
      const refDragEvents = args.slice(beforeRefDrag).filter((_, i) => sent[beforeRefDrag + i] === 'Input.dispatchMouseEvent');
      // After scrolling node 60 into view (scrolledY = 120), node 40's midpoint moved from y=220 to y=100, node 60 to y=520.
      assert.deepEqual([refDragEvents[0].type, refDragEvents[0].x, refDragEvents[0].y], ['mouseMoved', 140, 100]);
      assert.deepEqual([refDragEvents[1].type, refDragEvents[1].x, refDragEvents[1].y], ['mousePressed', 140, 100]);
      assert.deepEqual([refDragEvents.at(-1).type, refDragEvents.at(-1).x, refDragEvents.at(-1).y], ['mouseReleased', 340, 520]);

      // When scrolling toRef pushes ref above the viewport (y < 0), drag refuses before pressing the mouse.
      answers['DOM.scrollIntoViewIfNeeded'] = ({ backendNodeId }) => {
        if (backendNodeId === 60) scrolledY = 400;
        return {};
      };
      const beforeFarDrag = sent.length;
      const farDrag = await call('browser_act', { op: 'drag', ref: 40, toRef: 60 });
      assert.equal(farDrag.isError, true);
      assert.match(said(farDrag), /in view at once/);
      assert.equal(sent.slice(beforeFarDrag).filter((m) => m === 'Input.dispatchMouseEvent').length, 0);
    } finally {
      answers['DOM.getBoxModel'] = prevBox;
      answers['DOM.scrollIntoViewIfNeeded'] = prevScroll;
    }

    // Takeover mid-drag cancels the held mouse button right away (button: 'none', clickCount: 0) without hanging.
    const { driver } = await loaded;
    const prevMouse = answers['Input.dispatchMouseEvent'];
    try {
      let triggered = false;
      answers['Input.dispatchMouseEvent'] = (params) => {
        if (!triggered && params.type === 'mousePressed') {
          triggered = true;
          void press('takeover');
        }
        return {};
      };
      const beforeTakeover = sent.length;
      const interrupted = await call('browser_act', { op: 'drag', x: 20, y: 30, toX: 200, toY: 230 });
      assert.equal(interrupted.isError, true);
      assert.equal(driver.walk.mouse.down, false, 'mouse button must not remain held after takeover');
      const takeoverEvents = args.slice(beforeTakeover).filter((_, i) => sent[beforeTakeover + i] === 'Input.dispatchMouseEvent');
      const cancelRelease = takeoverEvents.find((e) => e.type === 'mouseReleased');
      assert.ok(cancelRelease, 'takeover mid-drag must dispatch a cancel mouseReleased');
      assert.deepEqual([cancelRelease.button, cancelRelease.buttons, cancelRelease.clickCount], ['none', 0, 0]);
      await press('handback');
    } finally {
      answers['Input.dispatchMouseEvent'] = prevMouse;
    }

    await call('browser_end');
    toExtension({ type: 'agent-gone' });
  });

  // Remembered walk secrets are redacted from tab titles, navigated URLs, and buffered console logs (including logs
  // recorded before the tree read learned the secret, and URL-encoded / base64 forms).
  it('redacts copied secrets from page titles, URLs, and console logs in agent sessions', async () => {
    const { current, driver } = await loaded;
    const prevGet = chrome.tabs.get;
    const prevNav = answers['Page.navigate'];
    let tabTitle = 'Issues';
    try {
      chrome.tabs.get = async () => ({ id: 11, windowId: 1, width: 800, height: 600, active: true, title: tabTitle });
      // Open a page with a secret in the title and URL (plain + base64) whose tree carries secret fields (hunter22, 918273).
      tabTitle = 'Verify 918273 — hunter22';
      const opening = call('browser_open', { url: `http://app.localhost:5173/verify?c=918273&b=${btoa('hunter22')}` });
      await until(() => current().ask?.kind === 'site', 'site ask for app.localhost');
      assert.deepEqual(await press('once'), { ok: true });
      const opened = await opening;
      assert.equal(opened.isError, undefined, said(opened));
      const textOut = said(opened);
      assert.ok(!textOut.includes('918273'), `title/url leaked 918273: ${textOut}`);
      assert.ok(!textOut.includes('hunter22'), `title/url leaked hunter22: ${textOut}`);
      assert.ok(!textOut.includes(btoa('hunter22')), `url leaked base64 secret: ${textOut}`);
      assert.match(textOut, /Verify \(number hidden\) — \(hidden\)/);
      assert.match(textOut, /http:\/\/app\.localhost:5173\/verify\?c=\(number hidden\)&b=\(hidden\)/);

      // Console errors echoing remembered secrets (plain, encoded, and buffered) are redacted too.
      fire('Runtime.executionContextCreated', { context: { id: 91, origin: 'http://app.localhost:5173', auxData: { isDefault: true } } });
      fire('Runtime.consoleAPICalled', {
        type: 'error',
        executionContextId: 91,
        args: [{ type: 'string', value: `Code rejected: 918273 / ${btoa('hunter22')} / hun%74er22` }],
        stackTrace: { callFrames: [{ url: 'http://app.localhost:5173/app.js', lineNumber: 9 }] },
      });
      // Simulate an entry buffered before the secret was known: read-time redaction still scrubs it.
      driver.walk.consoleErrors.push({ kind: 'error', message: 'Early log: 918273 and hunter22', page: driver.walk.url });
      const consoleRes = await call('browser_look', { kind: 'console' });
      assert.equal(consoleRes.isError, undefined, said(consoleRes));
      const consoleDump = said(consoleRes);
      for (const secret of ['918273', 'hunter22', btoa('hunter22'), 'hun%74er22']) {
        assert.equal(consoleDump.includes(secret), false, `console leaked ${secret}: ${consoleDump}`);
      }

      // Filmstrip refuses cleanly if a later frame learns a new secret so stale earlier frames are never returned.
      const prevExec = chrome.scripting.executeScript;
      let filmCalls = 0;
      chrome.scripting.executeScript = async ({ func, args }) => {
        if (func?.name === 'coverEchoes' && args?.[0] === true) {
          filmCalls += 1;
          return [{ frameId: 0, result: { covered: 0, bare: 0, learned: filmCalls === 2 ? ['lateFilmSecret99'] : [] } }];
        }
        return prevExec({ func, args });
      };
      try {
        const filmRes = await call('browser_look', { kind: 'filmstrip', seconds: 0.5 });
        assert.equal(filmRes.isError, true, 'filmstrip must refuse when a later frame discovers a new secret');
        assert.match(said(filmRes), /secret appeared/i);
      } finally {
        chrome.scripting.executeScript = prevExec;
      }

      // Filmstrip also refuses if a secret is learned after the last capture while bitmaps/sheet are being encoded.
      const prevTabsGet = chrome.tabs.get;
      let firedDuringEncode = false;
      chrome.tabs.get = async (id) => {
        if (!firedDuringEncode) {
          firedDuringEncode = true;
          fire('Runtime.bindingCalled', { name: '__impeccableWalkSecret', executionContextId: 1, payload: JSON.stringify({ id: 'enc1', value: 'encodeRaceSecret7', settled: true }) });
        }
        return prevTabsGet(id);
      };
      try {
        const encodeRes = await call('browser_look', { kind: 'filmstrip', seconds: 0.1 });
        assert.equal(encodeRes.isError, true, 'filmstrip must recheck secret generation after encoding before returning');
        assert.match(said(encodeRes), /secret appeared/i);
      } finally {
        chrome.tabs.get = prevTabsGet;
      }

      await call('browser_end');
      toExtension({ type: 'agent-gone' });
    } finally {
      chrome.tabs.get = prevGet;
      answers['Page.navigate'] = prevNav;
    }
  });

  // Catches Chrome MV3 rejecting sidePanel.open() without a user gesture: opens a focused extension popup window
  // with the trusted panel UI + amber '?' badge, focuses it on notification click, and closes it when answered.
  // Also catches an unanswered site prompt timing out and falsely reporting "didn't allow" instead of "no answer in time".
  it('opens a focused approval popup when sidePanel.open rejects and distinguishes timeout from denial', async () => {
    const { current } = await loaded;
    panel.openRejects = true;
    const realSetTimeout = globalThis.setTimeout;
    try {
      const popupsBefore = shown.popups.length;
      const closedBefore = shown.popupsClosed.length;
      const postedBefore = posted.length;
      const asked = call('browser_open', { url: 'https://portal.azure.com/' });
      await until(() => current().ask?.kind === 'site' && shown.popups.length > popupsBefore, 'focused approval popup to open');
      const popup = shown.popups.at(-1);
      assert.equal(popup.type, 'popup');
      assert.equal(popup.focused, true);
      assert.equal(popup.width, 440);
      assert.equal(popup.height, 460);
      assert.equal(popup.left, 580, 'approval popup centers horizontally on parent window');
      assert.equal(popup.top, 300, 'approval popup centers vertically on parent window');
      assert.equal(popup.url, 'chrome-extension://ext/walks/panel/panel.html?prompt=site');
      assert.equal(shown.badge, '?');
      assert.equal(shown.badgeBg, '#d97706');
      assert.equal(shown.badgeFg, '#ffffff');
      assert.ok(
        posted.slice(postedBefore).some((f) => f.event === 'ask-site' && f.host === 'portal.azure.com' && f.id === undefined),
        'must emit id-less ask-site event frame for Loop nudge',
      );

      // Answering Allow once opens the tab, closes the approval popup, and emits ask-site-done cleanly.
      assert.deepEqual(await press('once'), { ok: true });
      const opened = await asked;
      assert.equal(opened.isError, undefined, said(opened));
      assert.ok(shown.popupsClosed.slice(closedBefore).includes(popup.id), 'approval popup must close after Allow');
      assert.ok(
        posted.slice(postedBefore).some((f) => f.event === 'ask-site-done' && f.host === 'portal.azure.com' && f.id === undefined),
        'must emit id-less ask-site-done event frame after Allow',
      );
      assert.equal(shown.badge, '');

      // Even if a side panel was open on the original tab (tab 3), moving to a new site on the agent's own tab
      // (tab 11, where no tab-scoped side panel is open) must still open a focused approval popup, preserving
      // negative desktop coordinates on monitors left of or above the primary display.
      const prevWinGet = chrome.windows.get;
      chrome.windows.get = async () => ({ focused: true, state: 'normal', left: -1400, top: -900, width: 1400, height: 900 });
      panel.windows = [{ windowId: 1, tabId: 3 }];
      const popupsBeforeSecond = shown.popups.length;
      const secondAsk = call('browser_act', { op: 'goto', url: 'https://second.example/' });
      await until(() => current().ask?.kind === 'site' && shown.popups.length > popupsBeforeSecond, 'approval popup on second site');
      chrome.windows.get = prevWinGet;
      const secondPopup = shown.popups.at(-1);
      assert.equal(secondPopup.left, -920, 'preserves negative secondary-monitor X coordinate');
      assert.equal(secondPopup.top, -680, 'preserves negative secondary-monitor Y coordinate');
      assert.deepEqual(await press('no'), { ok: true });
      const secondRes = await secondAsk;
      assert.equal(secondRes.isError, true);
      assert.match(said(secondRes), /didn’t allow second\.example/);
      panel.windows = [];

      await call('browser_end');
      toExtension({ type: 'agent-gone' });

      // Timeout: speed up the 120s ask timer so it fires immediately, and verify the error says "No answer in time"
      // rather than falsely claiming the person denied the site, and still closes the approval popup.
      let firedAskTimer = false;
      globalThis.setTimeout = (fn, ms, ...rest) => {
        if (ms >= 100_000 && ms <= 300_000 && !firedAskTimer) {
          firedAskTimer = true;
          return realSetTimeout(fn, 25, ...rest);
        }
        return realSetTimeout(fn, ms, ...rest);
      };
      const popupsBeforeTimeout = shown.popups.length;
      const timedOut = await call('browser_open', { url: 'https://dash.cloudflare.com/' });
      assert.equal(firedAskTimer, true, 'expected askSite timeout timer to fire');
      assert.equal(timedOut.isError, true);
      assert.match(said(timedOut), /No answer in time to allow dash\.cloudflare\.com/);
      assert.doesNotMatch(said(timedOut), /didn[’']t allow/);
      const timeoutPopup = shown.popups.at(popupsBeforeTimeout);
      assert.ok(timeoutPopup, 'timeout path should have opened an approval popup');
      assert.ok(shown.popupsClosed.includes(timeoutPopup.id), 'approval popup must close on timeout');
      assert.equal(shown.badge, '');
      toExtension({ type: 'agent-gone' });
    } finally {
      globalThis.setTimeout = realSetTimeout;
      panel.openRejects = false;
    }
  });

  // Remote approvals: Allow once given where a journey was started opens that journey alone, as its own start, kept in
  // no list; a later change of the list never stops it.
  it('starts a journey on a site allowed for it alone, kept in no list, and only as its own start', async () => {
    const { current } = await loaded;
    const link = await import('../extension/walks/link.js');
    const SITE = 'https://shop.example';
    const block = JSON.stringify({ v: 1, outing: 'o1', socket: 'wss://impeccable.reviews/api/outings/o1/socket', ticket: 'ticket-0123456789', persona: { name: 'Mira', role: '' }, errand: { name: '', goal: 'Look around.', doneWhen: [] }, url: `${SITE}/`, allow: [] });
    const before = (await chrome.storage.local.get('agentSites')).agentSites;
    await chrome.storage.local.set({ agentSites: [] });
    try {
      assert.deepEqual(await link.startAgentJourney(block, undefined, () => true), { ok: false, why: 'url' });
      assert.deepEqual(await link.startAgentJourney(block, undefined, () => true, 'https://other.example'), { ok: false, why: 'url' });
      // The server's name for how the persona sees (`older-eyes`, persona-options.json) is taken, never dropped as unknown.
      assert.deepEqual(await link.startAgentJourney(block, 'older-eyes', () => true, SITE), { ok: true });
      assert.equal(current().state, 'waiting');
      assert.equal((await chrome.storage.session.get('handoff')).handoff?.sees, 'older');
      await chrome.storage.local.set({ agentSites: ['https://linear.app'] });
      for (const listener of listeners['storage-changed']) listener({ agentSites: { oldValue: [], newValue: ['https://linear.app'] } }, 'local');
      await turn();
      await turn();
      assert.equal(current().state, 'waiting');
    } finally {
      await link.endAgentJourney();
      await chrome.storage.local.set({ agentSites: before });
    }
  });
});

// Edge 3 of the approved design (Loop answer 01a234ac): align places a small icon by the pixels already drawn on the
// page (16-instrument-facts.js `opaque`). A cross-origin image taints the canvas and the browser refuses the read: the
// icon is placed by its box instead, and nothing is fetched or loaded to read it another way.
describe('align on a cross-origin icon', async () => {
  const { runInNewContext } = await import('node:vm');
  const source = readFileSync(path.join(ROOT, 'browser-bundle/16-instrument-facts.js'), 'utf8');
  /** The instrument facts of a page holding one 32 px icon, its canvas tainted or not; and what was loaded. */
  function factsOf(tainted) {
    const loaded = [];
    const canvas = () => ({
      width: 0, height: 0,
      getContext: () => ({
        font: '', measureText: () => ({}),
        drawImage() {},
        // As Chrome does: drawing a cross-origin image works, reading it back throws.
        getImageData(x, y, w, h) {
          if (tainted) throw Object.assign(new Error('The canvas has been tainted by cross-origin data.'), { name: 'SecurityError' });
          const data = new Uint8ClampedArray(w * h * 4);
          for (let py = 32; py < 96; py++) for (let px = 32; px < 96; px++) data[(py * w + px) * 4 + 3] = 255;
          return { data };
        },
      }),
    });
    const icon = {
      isConnected: true, tagName: 'IMG', parentElement: null, children: [], complete: true, naturalWidth: 32, naturalHeight: 32,
      getBoundingClientRect: () => ({ left: 10, top: 10, right: 42, bottom: 42, width: 32, height: 32 }),
      set src(v) { loaded.push(['src', v]); }, set crossOrigin(v) { loaded.push(['crossOrigin', v]); },
    };
    const context = {
      __impeccableSnapshot: {},
      document: { body: {}, createElement: (tag) => (tag === 'canvas' ? canvas() : loaded.push(['element', tag])), createTreeWalker: () => ({ nextNode: () => null }) },
      NodeFilter: { SHOW_TEXT: 4 },
      getComputedStyle: () => ({ display: 'inline', objectFit: 'fill', textAlign: 'left' }),
      window: { devicePixelRatio: 1 },
      Image: function Image() { loaded.push(['Image']); },
      fetch: (url) => { loaded.push(['fetch', url]); return Promise.reject(new Error('no')); },
      XMLHttpRequest: function XMLHttpRequest() { loaded.push(['XMLHttpRequest']); },
      createImageBitmap: () => { loaded.push(['createImageBitmap']); return Promise.reject(new Error('no')); },
    };
    runInNewContext(source, context);
    const facts = context.__impeccableSnapshot.instrumentFacts({ elements: [null, icon] });
    return { drawn: JSON.parse(JSON.stringify(facts.drawn)), loaded };
  }

  it('reads a same-origin icon’s drawn pixels, and refuses a cross-origin one’s, loading nothing either way', () => {
    const same = factsOf(false);
    assert.deepEqual(same.drawn.map(([id, d]) => [id, d.how, d.rect.left, d.rect.right]), [[1, 'opaque pixels', 18, 34]]);
    const cross = factsOf(true);
    assert.deepEqual(cross.drawn.map(([id, d]) => [id, d.how, d.rect.left, d.rect.right]), [[1, 'content box', 10, 42]]);
    assert.deepEqual([...same.loaded, ...cross.loaded], []);
  });
});
