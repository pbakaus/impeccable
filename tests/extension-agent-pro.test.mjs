// The store build's Pro check on the person's own agent (extension/walks/agent.js `admit`, REN-2053): the store package's
// own account worker and agent, on a stubbed Chrome, against a stand-in production server.
import { after, describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';

import { CLIENT_ID, PRODUCTION } from '../extension/account/flow.js';
import { stageStore } from '../scripts/lib/extension-manifests.js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const json = (status, body) => ({ status, ok: status >= 200 && status < 300, json: async () => body });
const turn = () => new Promise((resolve) => setTimeout(resolve, 5));
async function until(test, what) {
  for (let n = 0; n < 400; n++) { if (test()) return; await turn(); }
  assert.fail(`never: ${what}`);
}

const dir = mkdtempSync(path.join(tmpdir(), 'impeccable-agent-pro-'));
after(() => rmSync(dir, { recursive: true, force: true }));

describe('the store build lets an agent in only with Pro', () => {
  /** The server: whether it is reached, offers sign-in, and says Pro. */
  const server = { up: true, open: false, pro: false };
  const grant = () => ({ state: 'signed-in', issuer: PRODUCTION, resource: `${PRODUCTION}/extension/v1`, client: CLIENT_ID, refresh: 'refresh-0', retire: [] });
  const records = new Map();
  /** Each line to the CLI's host, with what was posted on it. */
  const ports = [];
  const alarms = new Set();
  const listeners = { message: [], alarm: [] };
  const on = (name) => ({ addListener: (fn) => listeners[name].push(fn) });
  const none = { addListener() {} };
  const area = (kept = {}) => ({ async get(keys) { return Object.fromEntries([keys].flat().map((key) => [key, kept[key]])); }, async set(values) { Object.assign(kept, values); }, async remove(key) { delete kept[key]; } });

  const later = (fn) => { setTimeout(fn); };
  const transaction = () => {
    const tx = {};
    const ask = (value) => { const req = {}; later(() => { req.result = value(); req.onsuccess?.(); later(() => tx.oncomplete?.()); }); return req; };
    tx.objectStore = () => ({ get: (key) => ask(() => records.get(key)), put: (value, key) => ask(() => { records.set(key, value); }), delete: (key) => ask(() => { records.delete(key); }) });
    return tx;
  };
  globalThis.indexedDB = { open() { const req = {}; later(() => { req.result = { createObjectStore() {}, close() {}, transaction }; req.onsuccess(); }); return req; } };
  globalThis.self = { location: { origin: 'chrome-extension://ext' } };
  const fetchedUrls = [];
  globalThis.fetch = async (url) => {
    if (!server.up) throw new TypeError('network');
    const at = String(url);
    fetchedUrls.push(at);
    if (at === `${PRODUCTION}/.well-known/oauth-authorization-server`) return json(200, { issuer: PRODUCTION, authorization_endpoint: 'https://app.impeccable.style/app/oauth/authorize', token_endpoint: `${PRODUCTION}/oauth/token`, revocation_endpoint: `${PRODUCTION}/oauth/revoke`, impeccable_sign_in_open: server.open, impeccable_extension_sign_in: server.open });
    if (at === `${PRODUCTION}/oauth/token`) return json(200, { token_type: 'Bearer', access_token: 'access', refresh_token: 'refresh-1', expires_in: 900 });
    if (at.startsWith(`${PRODUCTION}/extension/v1/me`)) return json(200, { email: 'mira@example.com', pro: server.pro });
    return json(404, {});
  };
  globalThis.chrome = {
    runtime: {
      id: 'ext', getURL: (file) => `chrome-extension://ext/${file}`, getManifest: () => ({ version: '0' }), onMessage: on('message'), onConnect: none, onStartup: none, onInstalled: none, async sendMessage() {}, async getContexts() { return []; },
      connectNative() {
        const port = { open: true, posted: [], onMessage: { addListener(fn) { port.say = fn; } }, onDisconnect: none, postMessage(message) {
          // As Chrome does on a line closed from this end.
          if (!port.open) throw new Error('Attempting to use a disconnected port object');
          port.posted.push(message);
        }, disconnect() { port.open = false; } };
        ports.push(port);
        return port;
      },
    },
    alarms: { onAlarm: on('alarm'), async get() {}, async create(name) { alarms.add(name); }, async clear(name) { alarms.delete(name); } },
    storage: { local: area({ welcomeSeen: true }), session: area(), sync: area(), onChanged: none },
    tabs: { onCreated: none, onUpdated: none, onRemoved: none, onReplaced: none, async query() { return []; }, async create() { return { id: 1 }; }, async get() { return null; } },
    debugger: { onEvent: none, onDetach: none },
    webNavigation: { onCommitted: none },
    action: { async setBadgeText() {}, async setBadgeBackgroundColor() {}, async setTitle() {} },
    sidePanel: { async open() {}, async close() {}, async setPanelBehavior() {}, async setOptions() {} },
    identity: { getRedirectURL: (to) => `https://ext.chromiumapp.org/${to}`, async launchWebAuthFlow() { return ''; } },
  };
  const loaded = (async () => {
    const root = path.join(dir, 'extension');
    stageStore(path.join(ROOT, 'extension'), root);
    // Chrome reads the worker's files as modules; Node needs to be told.
    writeFileSync(path.join(root, 'package.json'), '{"type":"module"}');
    const { current } = await import(pathToFileURL(path.join(root, 'walks/store.js')));
    await import(pathToFileURL(path.join(root, 'account/worker.js')));
    return { current };
  })();
  const ask = (account) => new Promise((resolve) => { for (const listener of listeners.message) listener({ account }, { id: 'ext', url: 'chrome-extension://ext/walks/panel/panel.html' }, resolve); });
  const lines = () => ports.filter((port) => port.open);
  /** A minute on: Chrome's alarm, while it is kept. */
  const minute = () => { assert.ok(alarms.has('agent-host'), 'the alarm is kept'); for (const listener of listeners.alarm) listener({ name: 'agent-host' }); };
  /** The server's offer as it changes: the worker keeps its last read a moment (session.js `OFFERS_SHARED_MS`). */
  const realNow = Date.now;
  let ahead = 0;
  Date.now = () => realNow() + ahead;
  after(() => { Date.now = realNow; });
  const offer = (next) => { Object.assign(server, next); ahead += 10 * 60_000; };

  it('opens no line and keeps no alarm while sign-in is off, signed out, or signed in without Pro', async () => {
    await loaded;
    await ask('status');
    assert.deepEqual([ports.length, alarms.has('agent-host')], [0, false], 'sign-in off');
    offer({ open: true });
    assert.equal((await ask('status')).signedIn, false);
    assert.deepEqual([ports.length, alarms.has('agent-host')], [0, false], 'signed out');
    records.set(PRODUCTION, grant());
    assert.equal((await ask('status')).pro, false);
    assert.deepEqual([ports.length, alarms.has('agent-host')], [0, false], 'no Pro');
  });

  it('opens the line with Pro, and keeps it while the server is out of reach', async () => {
    offer({ pro: true });
    assert.equal((await ask('status')).pro, true);
    assert.deepEqual([lines().length, alarms.has('agent-host')], [1, true]);
    offer({ up: false });
    await ask('status');
    assert.equal(lines().length, 1);
    offer({ up: true });
  });

  it('closes the line at the next minute once Pro has ended', async () => {
    offer({ pro: false });
    minute();
    await until(() => lines().length === 0, 'the line to close');
    assert.equal(alarms.has('agent-host'), false);
    offer({ pro: true });
    await ask('status');
    assert.equal(lines().length, 1);
  });

  it('ends the agent’s session on sign-out, and refuses a call that still comes', async () => {
    const { current } = await loaded;
    const [port] = lines();
    port.say({ id: 1, agent: 'claude-code', tool: 'browser_open', arguments: { url: 'https://linear.app/acme' } });
    await until(() => current().ask?.kind === 'site', 'the question');
    const out = ask('sign-out');
    await until(() => !port.open, 'the line to close');
    await out;
    assert.deepEqual([lines().length, alarms.has('agent-host'), current().ask], [0, false, null]);
    port.say({ id: 2, agent: 'claude-code', tool: 'browser_open', arguments: { url: 'https://linear.app/acme' } });
    await turn(); await turn();
    assert.equal(current().ask, null, 'nobody is asked for an agent with no account');
  });

  it('closes the line when the server turns sign-in off', async () => {
    records.set(PRODUCTION, grant());
    await ask('status');
    assert.equal(lines().length, 1);
    offer({ open: false });
    await ask('status');
    assert.deepEqual([lines().length, alarms.has('agent-host')], [0, false]);
  });

  it('throttles 1-minute agent-host alarms to avoid polling /me every minute and never sends /me?probe=1', async () => {
    offer({ open: true, pro: true });
    records.set(PRODUCTION, grant());
    await ask('status');
    const meBefore = fetchedUrls.filter((u) => u.includes('/extension/v1/me')).length;
    for (let i = 0; i < 5; i += 1) {
      ahead += 60_000;
      minute();
      await turn();
    }
    assert.equal(fetchedUrls.filter((u) => u.includes('/extension/v1/me')).length, meBefore, '1-minute ticks inside 10m window do not re-fetch /me');
    ahead += 5 * 60_000;
    minute();
    await until(() => fetchedUrls.filter((u) => u.includes('/extension/v1/me')).length === meBefore + 1, 're-checks /me after 10 minutes');
    assert.equal(fetchedUrls.filter((u) => u.includes('probe=1')).length, 0, 'never sends /me?probe=1');
  });
});
