import { after, test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import vm from 'node:vm';

import { stageFirefox, stageStore } from '../scripts/lib/extension-manifests.js';

const SOURCE = fileURLToPath(new URL('../extension/', import.meta.url));

const finding = { selector: '#card', findings: [
  { name: 'Low contrast', type: 'low-contrast', category: 'quality', detail: '2:1' },
  { name: 'Hard offset shadow', type: 'hard-offset-shadow', advisory: true, detail: '8px 8px 0' },
] };
const pageUrl = 'https://example.test/page#card';
const state = (findings = [finding]) => ({ findings, url: pageUrl, scanComplete: true });
const tick = () => new Promise(resolve => setImmediate(resolve));

// `account`: what the account worker answers each `{ account }` message with; leave it out for a browser without
// chrome.identity (Firefox), where the account script must stay out of the way. `root`: the build's folder, whose
// popup.html says which scripts run.
// `rules`: what detector/antipatterns.json holds (a fixture: the built file is git-ignored); left out, it fails to load.
// `sync`: what chrome.storage.sync holds (the detector's settings); the test reads it back as `h.sync`.
async function popup({ initial = state(), deferState = false, account, root = SOURCE, session, rules, sync = {}, search = '' } = {}) {
  const nodes = new Map();
  const element = (props = {}) => ({
    tagName: '', className: '', textContent: '', hidden: false, dataset: {}, attributes: {}, children: [], value: '', tabIndex: 0,
    classList: { toggle() {} }, listeners: {},
    addEventListener(type, callback) { this.listeners[type] = callback; },
    setAttribute(name, value) { this.attributes[name] = String(value); },
    getAttribute(name) { return this.attributes[name] ?? null; },
    removeAttribute(name) { delete this.attributes[name]; },
    focus() { if (h) h.document.activeElement = this; this.listeners.focus?.(); }, append(...kids) { this.children.push(...kids); }, replaceChildren(...kids) { this.children = kids; },
    ...props,
  });
  let h;
  // The page as popup.html marks it up: everything account.js finds hidden at first is hidden.
  const HIDDEN = [];
  const node = id => {
    if (!nodes.has(id)) nodes.set(id, element({ id, disabled: ['btn-copy-all', 'btn-toggle'].includes(id), hidden: HIDDEN.includes(id) }));
    return nodes.get(id);
  };
  const listeners = {};
  const event = name => ({ addListener(callback) { listeners[name] = callback; } });
  const writes = [];
  const messages = [];
  h = { nodes, node, writes, messages, sync, tab: { id: 7, windowId: 1, url: pageUrl, status: 'complete' }, rejectCopy: false };
  const body = element();
  h.document = { getElementById: node, createElement: tag => element({ tagName: tag.toUpperCase() }), body, activeElement: null };
  const context = vm.createContext({
    document: h.document,
    Date, setTimeout, clearTimeout, URL, URLSearchParams,
    async fetch(url) {
      if (!rules || !url.endsWith('detector/antipatterns.json')) throw new Error('not found');
      return { ok: true, async json() { return rules; } };
    },
    navigator: { clipboard: { async writeText(text) {
      if (h.copyGate) await h.copyGate;
      if (h.rejectCopy) throw new Error('Clipboard blocked');
      writes.push(text);
    } } },
    location: { search },
    chrome: {
      tabs: { query: async () => {
        if (h.queryGate) await h.queryGate;
        return h.tab ? [h.tab] : [];
      }, onUpdated: event('updated'), onActivated: event('activated') },
      ...(account ? { identity: {} } : {}),
      storage: {
        sync: { async get(defaults) { return { ...defaults, ...structuredClone(sync) }; }, async set(values) { Object.assign(sync, structuredClone(values)); } },
        ...(session ? { session: { async get(key) { return { [key]: session[key] }; }, async remove(key) { delete session[key]; } } } : {}),
      },
      runtime: {
        onMessage: event('message'),
        getURL: file => `chrome-extension://ext/${file}`,
        getManifest: () => ({ version: '9.9.9' }),
        sendMessage(message, callback) {
          messages.push(message);
          // An answer may be worked out from the message, and come later.
          if (message.account) { const answer = account[message.account]; void Promise.resolve(typeof answer === 'function' ? answer(message) : answer ?? { ok: false }).then(callback); return; }
          if (message.action === 'get-state') {
            if (deferState) h.deliverState = callback;
            // `initial` may answer per tab: a function of the tab asked about.
            else callback(typeof initial === 'function' ? initial(message.tabId) : initial);
          }
        },
      },
    },
  });
  // window.close is the popup closing itself; a test reads it as nothing more.
  const windowListeners = {};
  context.window = { close() {}, addEventListener(type, callback) { windowListeners[type] = callback; } };
  h.windowEvent = (type) => windowListeners[type]?.();
  const html = readFileSync(path.join(root, 'popup/popup.html'), 'utf8');
  for (const [, src] of html.matchAll(/<script src="([^"]+)"><\/script>/g)) {
    vm.runInContext(readFileSync(path.join(root, 'popup', src), 'utf8'), context);
  }
  await tick();
  h.broadcast = message => listeners.message(message);
  // The tab as it was at the event comes with it.
  h.navigate = change => listeners.updated(h.tab?.id ?? 7, change, { ...h.tab, ...change });
  h.activate = async tab => { h.tab = { windowId: 1, ...tab }; listeners.activated({ tabId: tab.id, windowId: 1 }); await tick(); };
  h.activateElsewhere = async () => { listeners.activated({ tabId: 99, windowId: 2 }); await tick(); };
  h.click = id => node(id).listeners.click();
  h.body = body;
  return h;
}

test('popup copies all active-tab findings with its URL and says it did', async () => {
  const h = await popup();
  assert.equal(h.node('btn-copy-all').disabled, false);
  await h.click('btn-copy-all');
  assert.equal(h.writes.length, 1);
  assert.match(h.writes[0], /URL: https:\/\/example.test\/page\n/);
  assert.match(h.writes[0], /Total findings: 2/);
  assert.match(h.writes[0], /## Advisories \(1\)/);
  // Each rule's page once, on its name where it first appears (REN-2889).
  const pages = [...h.writes[0].matchAll(/\]\((https:\/\/impeccable\.style\/slop\/[a-z0-9-]+\/)\)/g)].map((m) => m[1]);
  assert.equal(pages.length, new Set(pages).size, 'no rule is linked twice');
  assert.ok(pages.length > 0);
  assert.equal(h.node('copy-label').textContent, 'Copied');
});

test('popup distinguishes a clean scan from no scan or a failed scan', async () => {
  const h = await popup({ initial: { findings: [] } });
  assert.equal(h.node('btn-copy-all').disabled, true);
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([]) });
  assert.equal(h.node('btn-copy-all').disabled, false);
  await h.click('btn-copy-all');
  assert.match(h.writes[0], /found no anti-patterns/);
  assert.match(h.writes[0], /URL: https:\/\/example.test\/page\n/);
  assert.match(h.writes[0], /Total findings: 0/);
  h.broadcast({ action: 'scan-failed', tabId: 7, message: 'Scan blocked' });
  assert.equal(h.node('btn-copy-all').disabled, true);
  assert.equal(h.node('scan-error').textContent, 'Scan blocked');
});

const STATES = ['rest', 'scanning', 'found', 'clean', 'loading', 'blocked', 'too-big', 'failed'];
// Which detector states scan.css shows a part in: a rule showing it either names the state or excludes others.
function shownIn(part) {
  const css = readFileSync(path.join(SOURCE, 'shared/scan.css'), 'utf-8').replace(/\/\*[\s\S]*?\*\//g, '');
  const shows = [...css.matchAll(/([^{}]+)\{([^}]*)\}/g)]
    .filter(([, , body]) => /display:\s*(?!none)[\w-]+/.test(body))
    .flatMap(([, selectors]) => selectors.split(/,(?![^(]*\))/).map((s) => s.trim()))
    .filter((s) => part.test(s));
  const covers = (selector, shown) => {
    const states = (text) => [...text.matchAll(/\[data-state="([\w-]+)"\]/g)].map((m) => m[1]);
    const unnamed = [...selector.matchAll(/:not\(([^)]*)\)/g)].flatMap((m) => states(m[1]));
    const named = states(selector.replace(/:not\([^)]*\)/g, ''));
    return (named.length === 0 || named.includes(shown)) && !unnamed.includes(shown);
  };
  return STATES.filter((shown) => shows.some((s) => covers(s, shown)));
}

test('Copy for your agent shows wherever it works: after a scan that found something, and after a clean one', () => {
  assert.deepEqual(shownIn(/#btn-copy-all|\.scan-acts > \.btn/), ['found', 'clean']);
});

test('popup ignores background-tab and unscoped broadcasts', async () => {
  const h = await popup();
  for (const tabId of [8, undefined]) {
    h.broadcast({ action: 'findings-updated', tabId, findings: [], url: 'https://other.test/' });
    h.broadcast({ action: 'scan-failed', tabId, message: 'Other tab failed' });
  }
  await h.click('btn-copy-all');
  assert.match(h.writes[0], /Low contrast/);
  assert.doesNotMatch(h.writes[0], /other.test/);
});

test('a scan in progress disables copy until new results arrive', async () => {
  const h = await popup();
  await h.click('btn-scan');
  assert.equal(h.node('btn-copy-all').disabled, true);
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state() });
  assert.equal(h.node('btn-copy-all').disabled, false);
  h.broadcast({ action: 'scan-started', tabId: 7 });
  assert.equal(h.node('btn-copy-all').disabled, true);
});

for (const [label, change] of [
  ['another tab', { id: 8, url: pageUrl, status: 'complete' }],
  ['another page', { id: 7, url: 'https://example.test/next', status: 'complete' }],
  ['same-URL reload', { id: 7, url: pageUrl, status: 'loading' }],
  ['closed tab', null],
]) {
  test(`copy does not use old findings after ${label}`, async () => {
    const h = await popup();
    h.tab = change;
    await h.click('btn-copy-all');
    assert.equal(h.writes.length, 0);
    assert.equal(h.node('btn-copy-all').disabled, true);
    assert.match(h.node('scan-error').textContent, /Scan/);
  });
}

// Catches the side panel's Scan, which stays open across tabs, showing and taking the first tab's findings.
test('Scan follows the front tab: its saved findings, and only its updates', async () => {
  const other = 'https://example.test/other';
  const h = await popup({ initial: tabId => (tabId === 8 ? { findings: [], url: other, scanComplete: true } : state()) });
  assert.equal(h.node('count-number').textContent, '2');
  await h.activate({ id: 8, url: other, status: 'complete' });
  assert.deepEqual([h.node('count-number').textContent, h.node('btn-copy-all').disabled], ['0', false], 'the new tab’s clean scan');
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state() });
  assert.equal(h.node('count-number').textContent, '0', 'the tab left behind writes nothing here');
  h.broadcast({ action: 'findings-updated', tabId: 8, ...state(), url: other });
  assert.equal(h.node('count-number').textContent, '2');
});

test('navigation clears results before a same-URL reload completes', async () => {
  const h = await popup();
  h.navigate({ status: 'loading' });
  assert.equal(h.node('btn-copy-all').disabled, true);
  assert.equal(h.node('count-number').textContent, '0');
});

test('a delayed initial state cannot overwrite newer findings', async () => {
  const h = await popup({ deferState: true });
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state() });
  h.deliverState(state([]));
  await h.click('btn-copy-all');
  assert.match(h.writes[0], /Total findings: 2/);
});

test('clipboard rejection gives a visible retry message and keeps findings available', async () => {
  const h = await popup();
  h.rejectCopy = true;
  await h.click('btn-copy-all');
  assert.match(h.node('scan-error').textContent, /Couldn.*copy.*Try again/i);
  assert.equal(h.node('btn-copy-all').disabled, false);
  h.rejectCopy = false;
  await h.click('btn-copy-all');
  assert.equal(h.writes.length, 1);
  assert.equal(h.node('copy-label').textContent, 'Copied');
});


test('a new scan cancels copy while the active-tab query is pending', async () => {
  const h = await popup();
  let release;
  h.queryGate = new Promise(resolve => { release = resolve; });
  const copying = h.click('btn-copy-all');
  h.broadcast({ action: 'scan-started', tabId: 7 });
  release();
  await copying;
  assert.equal(h.writes.length, 0);
  assert.equal(h.node('btn-copy-all').disabled, true);
});

test('an old clipboard completion cannot mark a newer report copied', async () => {
  const h = await popup();
  let release;
  h.copyGate = new Promise(resolve => { release = resolve; });
  const copying = h.click('btn-copy-all');
  await tick();
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([]) });
  release();
  await copying;
  assert.equal(h.node('copy-label').textContent, 'Copy for your agent');
  assert.equal(h.node('btn-copy-all').disabled, false);
});


test('partial findings stay visible but cannot be copied before the visual pass completes', async () => {
  const h = await popup();
  await h.click('btn-scan');
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([]), scanComplete: false });
  assert.equal(h.node('btn-copy-all').disabled, true);
  assert.equal(h.node('btn-scan').disabled, false);
  await h.click('btn-copy-all');
  assert.equal(h.writes.length, 0);
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state(), scanComplete: false });
  assert.equal(h.node('count-number').textContent, '2');
  assert.equal(h.node('btn-copy-all').disabled, true);
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state() });
  await h.click('btn-copy-all');
  assert.match(h.writes[0], /Total findings: 2/);
});

for (const url of ['', 'https://example.test/previous']) {
  test(`restores hidden overlays without trusting stale scan URL ${url}`, async () => {
    const h = await popup({ initial: { ...state(), url, overlaysVisible: false } });
    assert.equal(h.node('toggle-label').textContent, 'Show outlines');
    assert.equal(h.node('btn-copy-all').disabled, true);
    h.broadcast({ action: 'findings-updated', tabId: 7, ...state() });
    assert.equal(h.node('toggle-label').textContent, 'Show outlines');
    await h.click('btn-toggle');
    assert.equal(h.node('toggle-label').textContent, 'Hide outlines');
  });
}

test('reopening restores scan progress and a failed scan message without old findings', async () => {
  const pending = await popup({ initial: { findings: [], url: '', scanComplete: false, scanning: true } });
  assert.equal(pending.node('count-number').textContent, '0');
  assert.equal(pending.node('btn-scan').disabled, false);
  assert.equal(pending.node('btn-copy-all').disabled, true);
  await pending.click('btn-scan');
  assert.equal(pending.messages.at(-1).action, 'scan');
  assert.equal(pending.messages.at(-1).tabId, 7);
  pending.broadcast({ action: 'scan-started', tabId: 7 });
  assert.equal(pending.node('btn-scan').disabled, false);
  assert.equal(pending.node('btn-copy-all').disabled, true);
  const failed = await popup({ initial: { findings: [], url: '', scanComplete: false, scanning: false, scanError: 'Snapshot failed' } });
  assert.equal(failed.node('count-number').textContent, '0');
  assert.equal(failed.node('btn-copy-all').disabled, true);
  assert.equal(failed.node('btn-scan').disabled, false);
  assert.equal(failed.node('scan-error').textContent, 'Snapshot failed');
  failed.broadcast({ action: 'scan-started', tabId: 7 });
  assert.equal(failed.node('scan-error').textContent, '');
});

// Catches REN-2936: a page past the capture's caps offered Scan again, which can't succeed. It is a web page, so Open a
// web page is not for it either: the headline and its one line, and nothing asks again by itself.
test('a page too big to scan says so in one line under the headline, with no Scan again and no Open a web page', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const line = 'This page is too big to scan. Try a smaller page.';
  const told = await popup({ initial: { findings: [] } });
  told.broadcast({ action: 'scan-failed', tabId: 7, message: line, tooBig: true });
  const reopened = await popup({ initial: { findings: [], url: '', scanComplete: false, scanning: false, scanError: line, scanTooBig: true } });
  for (const h of [told, reopened]) {
    assert.deepEqual([h.node('panel-scan').dataset.state, h.node('scan-error').textContent], ['too-big', line]);
    const asked = h.messages.length;
    t.mock.timers.tick(5000);
    await tick();
    assert.equal(h.messages.length, asked, 'only a page still loading is looked at again');
  }
  assert.deepEqual(shownIn(/\.scan-hd$/), STATES.filter((each) => !['found', 'blocked'].includes(each)));
  assert.deepEqual(shownIn(/\.scan-go$/), STATES.filter((each) => !['loading', 'blocked', 'too-big'].includes(each)));
  told.navigate({ status: 'loading' });
  told.navigate({ status: 'complete' });
  assert.equal(told.node('panel-scan').dataset.state, 'rest', 'the page loaded again can be scanned');
});

const signedIn = { ok: true, available: true, signedIn: true, email: 'mira@example.com' };

const stages = [];
after(() => { for (const dir of stages) rmSync(dir, { recursive: true, force: true }); });
function stagedStore() {
  const dir = mkdtempSync(path.join(tmpdir(), 'impeccable-store-'));
  stages.push(dir);
  stageStore(SOURCE, path.join(dir, 'extension'));
  return path.join(dir, 'extension');
}

// The popup is Firefox's alone (Chrome has the side panel, which holds Scan): the detector, asking nothing of an
// account even where one answers.
test('the popup is the detector alone, with no account', async () => {
  const h = await popup({ account: { status: { ok: true, available: true, signedIn: true, email: 'mira@example.com' } } });
  assert.equal(h.messages.some((m) => m.account), false);
  assert.equal(readFileSync(path.join(SOURCE, 'popup/popup.html'), 'utf8').includes('btn-pro'), false, 'no Impeccable Pro button');
  await h.click('btn-copy-all');
  assert.match(h.writes[0], /Total findings: 2/);
});

// The walk side panel (walks/panel/panel.js), run as a module against a stub DOM and a stubbed Chrome.
const where = (h) => h.app.querySelector('span.where')?.children[0]?.textContent ?? '';
const { STUBS } = await import('../extension/walks/panel/stub.js');
await import('../extension/shared/findings-report.js'); // panel.html loads it first
let panels = 0;
// `status` left out is a server that says no to sign-in: an answer that decides nothing is asked again on a timer.
async function sidePanel({ view, status = { ok: true, available: false }, signIn = { ok: false }, firstRunSeen = true, root = SOURCE, tab = 1, personas = [], apps = { ok: false }, cast = [], plan = { ok: false }, walk = { ok: true }, create = { ok: false }, remove = { ok: true }, journeys = { ok: false }, handoff, control = {}, mic = null, appForSite, hold = {}, connected, search = '', url = 'https://tidy.example/', align = { ok: false, why: 'unset' }, views = { ok: false, why: 'unset' }, check = { ok: false, why: 'unset' }, focusCheck = { ok: false, why: 'unset' }, heat = { ok: false, why: 'unset' }, animates = false } = {}) {
  const make = (tag) => ({
    tagName: tag.toUpperCase(), children: [], attributes: {}, dataset: {}, listeners: {}, style: {}, textContent: '', className: '', hidden: false, disabled: false,
    setAttribute(name, value) { this.attributes[name] = String(value); if (name.startsWith('data-')) this.dataset[name.slice(5).replace(/-(\w)/g, (_, c) => c.toUpperCase())] = String(value); },
    getAttribute(name) { return this.attributes[name] ?? null; },
    removeAttribute(name) { delete this.attributes[name]; },
    get classList() {
      const has = (name) => this.className.split(' ').includes(name);
      const toggle = (name, on = !has(name)) => { this.className = [...this.className.split(' ').filter((each) => each && each !== name), ...(on ? [name] : [])].join(' '); };
      return { contains: has, toggle, add: (name) => toggle(name, true), remove: (name) => toggle(name, false) };
    },
    addEventListener(type, callback) { (this.listeners[type] ??= []).push(callback); },
    // A node lives in one place, as in a page: appending it elsewhere takes it from its old parent.
    append(...kids) { for (const kid of kids.filter((k) => typeof k === 'object')) { if (kid.parentElement && kid.parentElement !== this) kid.parentElement.children = kid.parentElement.children.filter((k) => k !== kid); kid.parentElement = this; this.children.push(kid); } },
    replaceChildren(...kids) { for (const kid of this.children) kid.parentElement = null; this.children = []; this.append(...kids); },
    remove() { if (this.parentElement) this.parentElement.children = this.parentElement.children.filter((k) => k !== this); this.parentElement = null; },
    focus() { document.activeElement = this; },
    // `animates`: a browser that can, for the line that reads down the page while a check works.
    ...(animates ? { animate: () => ({ cancel() {}, finished: new Promise(() => {}) }), insertAdjacentHTML() {} } : {}),
    get firstElementChild() { return this.children[0] ?? null; },
    *nodes() { for (const kid of this.children) { yield kid; yield* kid.nodes(); } },
    // Enough of a selector for the panel: `tag`, `.class` and `[attr]` / `[attr="value"]`, one of each at most, and one
    // of those within another.
    querySelectorAll(selector) {
      const [outer, ...within] = selector.split(' ');
      if (within.length) return [...new Set(this.querySelectorAll(outer).flatMap((node) => node.querySelectorAll(within.join(' '))))];
      const [, tag, cls, attr, value] = selector.match(/^([a-z]*)(?:\.([\w-]+))?(?:\[([\w-]+)(?:="([^"]*)")?\])?$/);
      return [...this.nodes()].filter((node) => (!tag || node.tagName === tag.toUpperCase()) && (!cls || node.className.split(' ').includes(cls))
        && (!attr || (value === undefined ? attr in node.attributes : node.attributes[attr] === value)));
    },
    querySelector(selector) { return this.querySelectorAll(selector)[0] ?? null; },
  });
  const app = make('main');
  // panel.html's Scan box sits in the page beside #app, found only while it is still in the page.
  const scanBox = make('section');
  scanBox.attributes.id = 'panel-scan';
  const body = make('body');
  body.append(app, scanBox);
  const document = { body, activeElement: null, getElementById: (id) => id === 'panel-scan' ? [...body.nodes()].find((n) => n.attributes.id === 'panel-scan') ?? null : id === 'btn-scan' ? { click() {} } : app, createElement: make, createElementNS: (_, tag) => make(tag) };
  const sent = [];
  const opened = [];
  const ports = [];
  const local = { firstRunSeen, appForSite };
  const session = { view, connected, handoff };
  const changed = [];
  const activated = [];
  const updated = [];
  const messaged = [];
  let front = tab, at = url, load = 'complete';
  const area = (kept) => ({ async get(key) { return { [key]: kept[key] }; }, async set(values) { Object.assign(kept, values); }, async remove(key) { delete kept[key]; } });
  // The panel page's own events (`pagehide` as the panel closes), fired by `close`.
  const pageListeners = {};
  Object.assign(globalThis, {
    document, location: { search }, addEventListener(type, listener) { (pageListeners[type] ??= []).push(listener); },
    chrome: {
      // A persona made is in the list from then on, as the worker's is; one removed is gone from it. The account comes
      // as a copy, as a message does: a test changes it for the next answer only.
      runtime: { id: 'ext', onMessage: { addListener: (listener) => messaged.push(listener) }, getManifest: () => ({ version: '9.9.9' }), async openOptionsPage() { opened.push('options'); }, async sendMessage(message) { sent.push(message); if (message.action === 'align') return typeof align === 'function' ? align() : align; if (message.action === 'views') return typeof views === 'function' ? views() : views; if (message.action === 'check') return typeof check === 'function' ? check() : check; if (message.action === 'focus') return typeof focusCheck === 'function' ? focusCheck() : focusCheck; if (message.action === 'heat-open') return { ok: true }; if (message.action === 'heat') return typeof heat === 'function' ? heat() : heat; if (message.control) return control[message.control]; await hold[message.account]; if (message.account === 'create' && create.ok) personas.push(create.persona); if (message.account === 'remove' && remove.ok) personas.splice(personas.findIndex((p) => p.mine && p.slug === message.slug) >>> 0, 1); return { status: status && { ...status }, 'sign-in': signIn, personas: message.app ? { ok: true, personas: cast } : { ok: true, personas }, apps, plan, walk, create, remove, journeys }[message.account]; } },
      storage: { local: area(local), session: { ...area(session), onChanged: { addListener: (listener) => changed.push(listener) } } },
      action: { async openPopup() { opened.push('popup'); } },
      // Squint, Notan or Heat map's hold on a page: every look sent over it, whether the panel has let go, and what the page says back.
      tabs: { connect(id, { name }) { const port = { id, name, looks: [], held: true, postMessage(look) { this.looks.push(look); }, disconnect() { this.held = false; }, onMessage: { addListener(callback) { port.tell = async (message) => { callback(message); await tick(); }; } }, onDisconnect: { addListener(callback) { port.gone = async () => { port.held = false; callback(); for (let n = 0; n < 5; n += 1) await tick(); }; } } }; ports.push(port); return port; }, async create(made) { opened.push(made); }, async query() { return [{ id: front, url: at, status: load }]; }, onActivated: { addListener: (listener) => activated.push(listener) }, onUpdated: { addListener: (listener) => updated.push(listener) } },
    },
  });
  // `mic`: a browser that hears (speech recognition, the microphone given) and whose mic level can be read; it counts
  // the streams opened and ended, the frames asked for and cancelled, and the audio contexts closed.
  Object.assign(globalThis, mic ? {
    webkitSpeechRecognition: class { start() { mic.heard = this; this.onstart?.(); } stop() { this.onend?.(); } abort() {} },
    AudioContext: class { createAnalyser() { return { getByteTimeDomainData() {} }; } createMediaStreamSource() { return { connect() {} }; } async close() { mic.closed += 1; } },
    requestAnimationFrame: () => { mic.frames += 1; return mic.frames; },
    cancelAnimationFrame: () => { mic.cancelled += 1; },
  } : { webkitSpeechRecognition: undefined, AudioContext: undefined });
  Object.defineProperty(globalThis, 'navigator', { configurable: true, writable: true, value: { language: 'en-GB', permissions: { query: async () => ({ state: 'granted' }) },
    mediaDevices: { async getUserMedia() { mic.opened += 1; return { getTracks: () => [{ stop() { mic.stopped += 1; } }] }; } } } });
  await import(`${pathToFileURL(path.join(root, 'walks/panel/panel.js')).href}?n=${panels += 1}`);
  for (let n = 0; n < 5; n += 1) await tick();
  const acts = () => app.querySelectorAll('[data-act]').map((node) => node.attributes['data-act']);
  const show = async (next) => { for (const listener of changed) listener({ view: { newValue: next } }); await tick(); };
  const press = async (act) => { for (const listener of app.querySelector(`[data-act="${act}"]`).listeners.click) listener({}); for (let n = 0; n < 3; n += 1) await tick(); };
  const switchTo = async (id, next = at, status = 'complete') => { front = id; at = next; load = status; for (const listener of activated) listener({ tabId: id }); for (let n = 0; n < 3; n += 1) await tick(); };
  // What Chrome says of the tab in front, as Chromium sends it: a load is { status: 'loading' } as it commits, with the
  // address if it is another, then { status: 'complete' }. A move of the #fragment is sent the same way.
  // `ago`: how long since, by default as long as a check waits for a page that changed its own address to draw.
  const change = async (said, ago = 700) => { at = said.url ?? at; load = said.status ?? load; const { now } = Date; if (said.url) Date.now = () => now() - ago; for (const listener of updated) listener(front, said); Date.now = now; for (let n = 0; n < 5; n += 1) await tick(); };
  const navigate = (next) => change({ status: 'loading', url: next });
  const loaded = () => change({ status: 'complete' });
  const reload = async () => { await change({ status: 'loading' }); await loaded(); };
  // Chrome has another tab in front, and the panel hasn't heard yet (its onActivated still to come).
  const moveFront = (id, next = at) => { front = id; at = next; };
  const close = () => { for (const listener of pageListeners.pagehide ?? []) listener({}); };
  const focus = async () => { for (const listener of pageListeners.focus ?? []) listener({}); for (let n = 0; n < 3; n += 1) await tick(); };
  // What the worker or a page sends the panel.
  const message = async (said, sender) => { for (const listener of messaged) listener(said, sender); for (let n = 0; n < 5; n += 1) await tick(); };
  return { app, body: document.body, message, scanBox, ports, sent, opened, local, session, acts, show, press, switchTo, change, navigate, loaded, reload, moveFront, close, focus };
}

test('the side panel shows a finished walk on its own tab alone, with one button to its results naming the count', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const issues = [{ step: 5, page: '/edit.html', what: 'Not saved' }, { step: 8, page: '/', what: 'Gone at once' }];
  const replayUrl = 'https://impeccable.reviews/app/tidy/outings/o-1';
  const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, { type: 'finish', outcome: { finished: true, issues }, replayUrl }].reduce(reduce, STUBS.waiting);
  const h = await sidePanel({ view: ended, status: signedIn, tab: 7 });
  const results = () => h.app.querySelector('[data-act="results"]');
  assert.deepEqual([h.body.dataset.screen, results().attributes['data-issues']], ['end', '2']);
  await h.switchTo(8);
  assert.equal(h.body.dataset.screen, 'home');
  await h.show({ ...STUBS.walking, tab: 7 });
  assert.deepEqual([h.body.dataset.screen, h.acts()], ['walking', ['stop']], 'a walk under way shows on every tab, with Stop alone');
  await h.show(ended);
  await h.switchTo(7);
  await h.press('results');
  assert.deepEqual([h.opened.map((made) => made.url), h.body.dataset.screen], [[replayUrl], 'home'], 'the results open, and the panel goes home');
  const later = await sidePanel({ view: ended, status: signedIn, tab: 8 });
  assert.equal(later.body.dataset.screen, 'home', 'opened later on another tab');
  const back = await sidePanel({ view: ended, status: signedIn, tab: 7 });
  await back.press('back');
  assert.deepEqual([back.body.dataset.screen, back.opened], ['home', []], 'Back in the top row goes home and opens nothing');
});

// Catches the end keeping the walk's own count after its review settled another: the server tells the panel nothing after
// `finish`, so the end reads its journey's row again by id while the review runs, and stops once it settles or is left.
test('the end screen says the count and ending its review settled, read again by the journey’s id', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { reduce } = await import('../extension/walks/view.js');
  const { COPY } = await import('../extension/walks/panel/copy.js');
  const issues = [{ step: 5, page: '/edit.html', what: 'Not saved' }, { step: 8, page: '/', what: 'Gone at once' }];
  const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, { type: 'finish', outcome: { finished: true, issues, ending: { outcome: 'friction' } }, replayUrl: 'https://impeccable.reviews/app/tidy/outings/o-1' }].reduce(reduce, STUBS.waiting);
  const row = { id: 'o-1', task: 'Add a to-do', persona: { name: 'Mira' }, at: 1, url: 'https://impeccable.reviews/app/tidy/outings/o-1', repo: null };
  const reads = [{ ...row, outcome: 'running', issues: 2, ending: null }, { ...row, outcome: 'done', issues: 0, ending: 'through' }];
  const h = await sidePanel({ view: ended, status: signedIn, tab: 7, handoff: { outing: 'o-1' }, journeys: { ok: true, get journeys() { return [reads.length > 1 ? reads.shift() : reads[0]]; } } });
  const said = () => [h.app.querySelector('[data-act="results"]').attributes['data-issues'], h.app.querySelector('[role="status"]').textContent];
  const wait = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 5; n += 1) await tick(); };
  const asked = () => h.sent.filter((m) => m.account === 'journeys').map((m) => m.id);
  assert.deepEqual(said(), ['2', COPY.end.friction('Robert')]);
  await wait(3000);
  assert.deepEqual([said(), asked()], [['2', COPY.end.friction('Robert')], ['o-1']], 'still on the way: as the walk left it');
  await wait(10_000);
  assert.deepEqual([said(), asked()], [['0', COPY.end.through('Robert')], ['o-1', 'o-1']], 'settled: its count and ending, in place');
  await wait(600_000);
  assert.equal(asked().length, 2, 'asked no more once settled');
  // Left (the results opened): asked no more, and a new walk starts from its own count.
  const left = await sidePanel({ view: ended, status: signedIn, tab: 7, handoff: { outing: 'o-1' }, journeys: { ok: true, journeys: [{ ...row, outcome: 'running', issues: 2, ending: null }] } });
  await left.press('results');
  t.mock.timers.tick(600_000);
  for (let n = 0; n < 5; n += 1) await tick();
  assert.deepEqual(left.sent.filter((m) => m.account === 'journeys').length, 0);
});

// Catches the panel counting why a journey stopped partway as one of its issues, where the terminal counts only the rest.
test('the side panel counts a journey that stopped partway by its issues, never the reason it stopped', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const fix = [{ step: 1, page: '/', what: 'No price' }, { step: 2, page: '/', what: 'No delivery date' }];
  const left = { step: 3, page: '/signup', what: 'Left: It wanted an account.' };
  for (const outcome of [{ finished: false, issues: [left, ...fix] }, { finished: false, issues: fix, stop: left }, { finished: false, issues: [{ ...left, stop: true }, ...fix] }]) {
    const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, { type: 'finish', outcome, replayUrl: 'https://impeccable.reviews/app/tidy/outings/o-1' }].reduce(reduce, STUBS.waiting);
    assert.deepEqual([ended.outcome.issues.map((one) => one.what), ended.outcome.stop?.what], [fix.map((one) => one.what), left.what]);
    const h = await sidePanel({ view: ended, status: signedIn, tab: 7 });
    assert.equal(h.app.querySelector('[data-act="results"]').attributes['data-issues'], '2');
  }
  // A journey that got there keeps every issue: only an unfinished one's first can be why it stopped.
  const through = [{ type: 'opened', name: 'Mira', tab: 7 }, { type: 'finish', outcome: { finished: true, issues: [left, ...fix] } }].reduce(reduce, STUBS.waiting);
  assert.deepEqual([through.outcome.issues.length, through.outcome.stop], [3, null]);
});

// The store reviewer has no app page to open (no app session, by design): a finished journey's issues are listed in the
// panel instead of a button to a page that asks it to sign in, and History's rows open nothing.
test('the side panel lists a finished journey’s issues and opens no app page for an account with no app', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const { HISTORY } = await import('../extension/walks/panel/stub.js');
  const issues = [{ step: 5, page: '/edit.html', what: 'Not saved', said: 'I pressed Save and nothing changed.' }, { step: 8, page: '/', what: 'Gone at once' }];
  const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, { type: 'finish', outcome: { finished: true, issues }, replayUrl: 'https://impeccable.reviews/app/-/outings/o-1' }].reduce(reduce, STUBS.waiting);
  const reviewer = { ...signedIn, noApp: true };
  const h = await sidePanel({ view: ended, status: reviewer, tab: 7 });
  const list = h.app.querySelectorAll('ol.end-issues');
  assert.deepEqual([h.body.dataset.screen, h.acts().includes('results'), list.length, list[0]?.children.length], ['end', false, 1, 2]);
  const mira = [{ name: 'Mira', role: '', slug: 'mira' }];
  const past = await sidePanel({ view: STUBS.idle, status: reviewer, personas: mira, journeys: { ok: true, journeys: HISTORY } });
  await past.press('history');
  for (let n = 0; n < 3; n += 1) await tick();
  // Rows, but not buttons: nothing to press, so nothing opens.
  assert.deepEqual([past.app.querySelectorAll('button.hist-row').length, past.app.querySelectorAll('div.hist-row').length, past.opened], [0, HISTORY.length, []]);
});

// Catches a paused screen that never tells the person to take over when a passkey or phone sign-in was held.
test('the side panel’s sign-in pause says how else to sign in only once a write was held, and not after Continue', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const h = await sidePanel({ view: STUBS['paused-sign-in'], status: signedIn, control: { resume: { ok: false, why: 'sign-in' } } });
  const hinted = () => [h.acts(), h.app.querySelectorAll('[data-hint="stop-and-restart"]').length];
  const why = () => h.app.querySelectorAll('[data-refused]').map((node) => node.attributes['data-refused']);
  const resume = () => h.app.querySelector('[data-act="resume"]').textContent;
  const atSignIn = resume();
  await h.show(STUBS.paused);
  assert.notEqual(resume(), atSignIn, 'a sign-in pause names its Continue apart from a plain pause, the same command');
  await h.show(STUBS['paused-sign-in']);
  assert.deepEqual(hinted(), [['resume', 'stop'], 0], 'no write held');
  // Continue refused (the worker answers no `ok`): the pause is drawn again as it stands, here with a write held.
  h.session.view = STUBS['paused-sign-in-held'];
  await h.press('resume');
  assert.deepEqual([...hinted(), why(), document.activeElement?.attributes['data-act']], [['resume', 'stop'], 1, ['sign-in'], 'resume'], 'why it was refused, no new control, focus kept');
  await h.show(reduce(STUBS['paused-sign-in-held'], { type: 'resume' }));
  assert.deepEqual([...hinted(), why()], [['stop'], 0, []], 'gone once the walk goes on');
});

// A walk started from the terminal or the walk page has no persona picked here: its face is the one the server sends.
test('the side panel wears the face the server sends for a walk started elsewhere, and the letter without one', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const face = 'data:image/jpeg;base64,/9j/AAAA';
  const shown = async (persona) => {
    const h = await sidePanel({ view: reduce(STUBS.walking, { type: 'brief', persona }), status: signedIn });
    const head = h.app.querySelector('.walk-head').children.find((node) => node.className.split(' ').includes('face'));
    return [String(head.attributes.style).includes(`url("${face}")`), head.children.length];
  };
  assert.deepEqual(await shown({ name: 'Talia', role: 'Employee', face }), [true, 0]);
  assert.deepEqual(await shown({ name: 'Talia', role: 'Employee', face: 'https://elsewhere.example/t.jpg' }), [false, 1], 'only a data: picture');
});

// REN-2685 (Paul's pick, Loop answer 01a235b8): the person's own agent walking wears a face too, with the robot at its
// corner whose eyes follow the step: the agent has no picture, so its initial in the face's circle.
test('the side panel wears a face with the robot badge while the person’s own agent walks, its eyes on what the agent is doing', async () => {
  const h = await sidePanel({ view: STUBS['agent-walking'], status: signedIn });
  const head = h.app.querySelector('.walk-head').children.find((node) => node.className === 'agent-face');
  assert.ok(head, 'a face, not an empty head');
  const [face, robot] = head.children;
  assert.deepEqual([face.className.split(' ')[0], face.children[0].textContent, robot.className, String(robot.attributes.style).includes('width:47px')], ['face', 'C', 'robot', true], '42% of the 112px face');
  assert.equal(robot.attributes['data-eyes'], 'sure', 'flat while it drives the page');
  const eyes = async (stub) => {
    const shown = await sidePanel({ view: STUBS[stub], status: signedIn });
    return shown.app.querySelector('.walk-head').children.find((node) => node.className === 'agent-face').children[1].attributes['data-eyes'];
  };
  assert.deepEqual([await eyes('agent-asking'), await eyes('agent-asking-more')], ['looking', 'looking'], 'round while it waits for the person’s Allow');
  const persona = await sidePanel({ view: STUBS.walking, status: signedIn });
  assert.equal(persona.app.querySelector('.walk-head').children.find((node) => node.className === 'agent-face'), undefined, 'a persona walking keeps its face alone');
});

// The list keeps its rows, so they can slide to their new places rather than being drawn again.
// Catches: the time left missing from a question the server sent a deadline with, made up for one it sent none with,
// or left standing as the minutes go.
test('the side panel’s question says the time left from the server’s deadline, and counts it down', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 1_800_000_000_000 });
  const asking = (until) => sidePanel({ view: { ...STUBS.asking, ask: { ...STUBS.asking.ask, until } }, status: signedIn });
  const left = (h) => h.app.querySelector('[data-act="ask-left"]')?.textContent ?? null;
  const h = await asking(Date.now() + 4 * 60_000 + 20_000);
  const first = left(h);
  t.mock.timers.tick(2 * 60_000);
  assert.deepEqual([first, left(h), left(await asking(Date.now() + 30_000)), left(await asking(undefined))], ['About 4 min left', 'About 2 min left', 'Less than a minute left', null]);
});

// Catches: no time left at a sign-in pause or on a waiting journey's site question, a line still shown once the time is
// past or the pause is over, and the panel redrawn for every poll that says the same time again.
test('the side panel says the time left at a sign-in pause and on a waiting journey’s site question, from the server’s deadline', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 1_800_000_000_000 });
  const { reduce } = await import('../extension/walks/view.js');
  const left = (h) => h.app.querySelector('[data-act="ask-left"]')?.textContent ?? null;
  const paused = (until) => reduce(STUBS['paused-sign-in'], { type: 'deadline', until });
  const pausedAt = paused(Date.now() + 6 * 60_000);
  const site = (until) => ({ ...STUBS['agent-asking'], ask: { ...STUBS['agent-asking'].ask, ...(until ? { until } : {}) } });
  assert.deepEqual([
    left(await sidePanel({ view: pausedAt, status: signedIn })),
    left(await sidePanel({ view: paused(Date.now() - 1_000), status: signedIn })),
    left(await sidePanel({ view: STUBS['paused-sign-in'], status: signedIn })),
    left(await sidePanel({ view: site(Date.now() + 3 * 60_000), status: signedIn })),
    left(await sidePanel({ view: site(undefined), status: signedIn })),
    reduce(pausedAt, { type: 'deadline', until: pausedAt.heldUntil + 2_000 }) === pausedAt,
    reduce(pausedAt, { type: 'resume' }).heldUntil,
  ], ['About 6 min left', null, null, 'About 3 min left', null, true, undefined]);
});

test('the side panel’s steps list keeps its rows as a step comes, and the current step is the newest', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const h = await sidePanel({ view: STUBS.walking, status: signedIn });
  const rows = () => h.app.querySelector('.sofar').children;
  const before = [...rows()];
  await h.show(reduce(STUBS.walking, { type: 'step', step: { n: 7, did: 'Clicked “Delete”' } }));
  const after = rows();
  assert.deepEqual([after.length, after.slice(1).every((row, i) => row === before[i]), after.filter((row) => row.className === 'now').map((row) => row.attributes['data-n'])],
    [before.length + 1, true, ['7']]);
});

// Catches a journey nothing works in looking like one going well: no mark on the tries, the same calm face, and an end
// that gives no reason or no way on. A page that only has no more to scroll is no trouble.
test('the side panel shows a persona who is stuck, as it happens and at the end', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const h = await sidePanel({ view: STUBS.stuck, status: signedIn });
  const live = () => [h.app.querySelector('.walk-head').className.includes('is-stuck'), h.app.querySelectorAll('.missed').length];
  assert.deepEqual(live(), [true, 3]);
  await h.show(reduce(STUBS.stuck, { type: 'step', step: { n: 4, did: 'Clicked “Menu”' } }));
  assert.deepEqual(live(), [false, 3], 'one that worked ends it');
  const marked = [];
  for (const step of [{ n: 4, did: 'Tried to click “Menu”', missed: true }, { n: 4, did: 'Clicked “Menu”' }]) {
    await h.show(reduce(STUBS.stuck, { type: 'step', step }));
    marked.push(h.app.querySelectorAll('[data-missed]').length);
  }
  assert.deepEqual(marked, [4, 3], 'a step told again keeps no mark it lost');
  const scrolls = [1, 2].map((n) => ({ type: 'step', step: { n, did: 'Tried to scroll down', missed: true } }));
  await h.show(scrolls.reduce(reduce, { ...STUBS.stuck, steps: [] }));
  assert.deepEqual(live(), [false, 2]);

  const { stuck, ...outcome } = STUBS['stuck-end'].outcome;
  const said = () => [...h.app.querySelector('div.stuck').nodes()].map((node) => node.textContent).join(' ');
  await h.show({ ...STUBS['stuck-end'], tab: 1 });
  assert.ok(said().includes(stuck.why));
  assert.equal(h.app.querySelector('div.stuck mark').textContent, 'Claude artifact');
  await h.show({ ...STUBS['stuck-end'], tab: 1, outcome: { ...outcome, stuck: { why: stuck.why, fix: '' } } });
  assert.ok(said().includes('Nothing on this page works.'), 'with nothing to do, why the persona left');
});

test('the side panel’s Sees tips give the figure for the picked persona’s age band, and name them only when the card gives an age', async () => {
  const personas = [{ name: 'Zoe', role: 'A 24-year-old design student', slug: 'zoe' }, { name: 'Ben', role: 'A 70-year-old retired builder', slug: 'ben' }, { name: 'Ada', role: 'A mum with a 3-year-old', slug: 'ada' }];
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas });
  const facts = () => ['normal', 'older'].map((sees) => h.app.querySelector(`[data-act="sees-${sees}"]`).attributes['aria-description']);
  const seen = [];
  for (const [i, who] of personas.entries()) {
    await h.press(`pick-${i}`);
    seen.push(facts().map((fact) => [fact.match(/\d+ in \d+/)[0], fact.includes(who.name)]));
  }
  assert.deepEqual(seen, [
    [['5 in 10', true], ['1 in 100', true]],
    [['8 in 10', true], ['4 in 10', true]],
    [['6 in 10', false], ['2 in 10', false]],
  ]);
});

// Catches the Sees figures staying general when a persona just made gets its age from the profile after reaching home.
test('the side panel’s Sees figures follow a profile that arrives after the persona reaches home', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const personas = [{ name: 'Maya', role: '', slug: 'default:maya', default: true }];
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas, create: { ok: true, persona: { name: 'Nora', role: 'Night nurse', slug: 'nora', mine: true } } });
  await h.press('make-persona');
  h.app.querySelector('textarea').value = 'A night-shift nurse checking HR forms on break.';
  await h.press('make');
  await h.press('confirm');
  const fact = () => h.app.querySelector('[data-act="sees-normal"]').attributes['aria-description'];
  assert.equal(fact().includes('Nora'), false);
  personas[1] = { ...personas[1], about: 'A 24-year-old nurse on nights.' };
  t.mock.timers.tick(3000);
  for (let n = 0; n < 5; n += 1) await tick();
  assert.deepEqual([fact().match(/\d+ in \d+/)[0], fact().includes('Nora')], ['5 in 10', true]);
});

// Catches the home losing what tells a person what to do: the question with the persona's name, an example task, and the
// picked persona's line, whose See more folds the faces away and See less brings them back.
test('the side panel’s home asks what the persona should get done, shows an example, and folds the faces for the full profile', async () => {
  const about = 'Uses mobile apps and gaming interfaces daily, so expects fast pages and gives up on long forms.';
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Milo', role: 'A gamer', about, slug: 'milo', mine: true, face: 'https://impeccable.reviews/m.jpg' }, { name: 'Maya', role: 'A 19-year-old student', slug: 'default:maya', default: true }] });
  assert.equal(h.body.dataset.screen, 'home');
  const text = (selector) => h.app.querySelector(selector)?.textContent;
  assert.deepEqual([text('.goal-q em'), text('.example .bubble'), text('.who .label')], ['try', 'Find a pair of wireless headphones and check its return policy.', 'Pick a persona'], 'the question’s marked words, the example task and the label');
  const { COPY } = await import('../extension/walks/panel/copy.js');
  assert.deepEqual(COPY.home.goal('Dmitry'), ['What should Dmitry ', 'try', ' on your site?'], 'a name holding the marked word leaves the question whole, with only its own word marked');
  const line = () => h.app.querySelector('.who-about');
  const more = () => h.app.querySelector('[data-act="about-more"]');
  const folded = () => 'hidden' in h.app.querySelector('.cast-wrap').attributes;
  assert.deepEqual([line().attributes['data-full'], more().attributes['aria-expanded'], folded()], [' uses mobile apps and gaming interfaces daily, so expects fast pages and gives up on long forms.', 'false', false], 'the profile reads on from the name (“Milo uses…”), the faces shown');
  await h.press('about-more');
  assert.deepEqual([more().attributes['aria-expanded'], folded(), text('[data-act="about-more"]')], ['true', true, 'See less'], 'See more: the faces fold away');
  await h.press('about-more');
  assert.deepEqual([more().attributes['aria-expanded'], folded()], ['false', false], 'See less: the faces come back');
  await h.press('about-more');
  await h.press('pick-1');
  assert.deepEqual([line().attributes['data-full'], more().attributes['aria-expanded'], folded()], [', a 19-year-old student', 'false', false], 'another persona: their role after a comma, and the line closed again');
});

test('a risky question mid-journey says what the step does, as the plan does; going to another site says nothing of the kind', async () => {
  for (const [view, said] of [[STUBS.asking, 1], [STUBS['asking-go'], 0]]) {
    const h = await sidePanel({ view, status: signedIn });
    assert.deepEqual([h.app.querySelectorAll('.ask').length, h.app.querySelectorAll('.ask .undone').length], [1, said]);
  }
});

test('the side panel plans before it walks: Send asks for a plan, a risky one asks to go ahead, Start walk sends its id, Edit brings the words back', async (t) => {
  // Alex, their own, has no face yet: the panel's waits for it run on these timers.
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const plan = { id: 'p-1', risky: true, steps: [{ text: 'Add a to-do', risky: false }, { text: 'Delete it', risky: true, kind: 'delete' }] };
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: 'Studio manager', slug: 'mira', face: 'https://impeccable.reviews/m.jpg' }, { name: 'Alex', role: '', mine: true, slug: 'alex', sees: 'colour-blind' }, { name: 'Maya', role: '', slug: 'default:maya', default: true, device: 'mobile' }], plan: { ok: true, plan }, tab: 7 });
  assert.equal(h.body.dataset.screen, 'home');
  await h.press('pick-2');
  assert.equal(h.app.querySelector('[data-act="size-phone"]').attributes['aria-pressed'], 'true', 'the card’s own screen is filled in');
  await h.press('pick-1');
  const pressed = (act) => h.app.querySelector(`[data-act="${act}"]`).attributes['aria-pressed'];
  assert.deepEqual([pressed('sees-colour-blind'), pressed('size-desktop')], ['true', 'true'], 'the card’s own sight is filled in, and the person’s own screen is back');
  const box = h.app.querySelector('textarea');
  box.value = 'Add a to-do, then delete it.';
  await h.press('send');
  assert.deepEqual(JSON.parse(JSON.stringify(h.sent.filter((m) => m.account === 'plan'))), [{ account: 'plan', persona: { mine: 'alex' }, task: 'Add a to-do, then delete it.', tabId: 7, device: 'desktop' }]);
  assert.deepEqual([h.body.dataset.screen, h.app.querySelectorAll('[data-risky]').length, h.app.querySelectorAll('[data-confirm]').length], ['plan', 1, 1]);
  // The risky step says what it does, not only a mark.
  assert.deepEqual([h.app.querySelector('[data-risky]').attributes['data-kind'], h.app.querySelectorAll('[data-risky] .undone').length], ['delete', 1]);
  await h.press('edit');
  assert.deepEqual([h.body.dataset.screen, h.app.querySelector('textarea').value], ['home', 'Add a to-do, then delete it.']);
  await h.press('sees-older');
  await h.press('send');
  await h.press('start');
  // How the persona sees goes with the journey: the one picked for it, and the next journey starts from the card again.
  assert.deepEqual(h.sent.filter((m) => m.account === 'walk').map((m) => [m.persona, m.plan, m.tabId, m.walker.name, m.sees]), [[{ mine: 'alex' }, 'p-1', 7, 'Alex', 'older']]);
  await h.show(STUBS.stopped);
  await h.press('home');
  assert.equal(pressed('sees-colour-blind'), 'true');
  const expired = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }], plan: { ok: true, plan }, walk: { ok: false, why: 'plan' } });
  assert.equal(expired.app.querySelector('[data-act="sees-normal"]').attributes['aria-pressed'], 'true', 'a card that says nothing sees normally');
  await expired.press('sees-older');
  expired.app.querySelector('textarea').value = 'Add a to-do.';
  await expired.press('send');
  await expired.press('start');
  assert.deepEqual([expired.body.dataset.screen, expired.sent.find((m) => m.account === 'walk').sees], ['home', 'older'], 'a plan the server refuses goes back to the box');
});

// A journey refused for its page or for the account says what would work: localhost is one of the pages a journey
// opens, and an account without Pro hears that journeys come with it and where its trial starts.
test('a refused journey on localhost or without Pro says what would work', async () => {
  for (const [why, says] of [['bad-url', ['localhost', 'public']], ['not-pro', ['Pro', 'trial', 'Plan']]]) {
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }], plan: { ok: false, why }, url: 'http://localhost:5173/' });
    h.app.querySelector('textarea').value = 'Add a to-do.';
    await h.press('send');
    const note = h.app.querySelector('[role="alert"]')?.textContent ?? '';
    assert.deepEqual([h.body.dataset.screen, says.filter((word) => !note.includes(word))], ['home', []], `${why}: ${note}`);
  }
});

// + opens Make a persona: a description makes one, and Use them picks it; a refusal says why and keeps the words.
for (const [label, create] of [['made', { ok: true, persona: { name: 'Rosa', role: 'A night-shift nurse', slug: 'rosa', mine: true } }], ['refused', { ok: false, why: 'limit', max: 3 }]]) {
  test(`the side panel makes a persona from a description: ${label}`, async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    // A list that came back empty is one that didn't load: never an empty home.
    const empty = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [] });
    assert.deepEqual(empty.acts().filter((act) => act === 'retry' || act === 'make-persona'), ['retry']);
    // Three of their own, the server's limit: the + says why and opens nothing.
    const full = await sidePanel({ view: STUBS.idle, status: signedIn, personas: ['rosa', 'theo', 'june'].map((slug) => ({ name: slug, role: '', slug, mine: true })) });
    await full.press('make-persona');
    assert.deepEqual([full.body.dataset.screen, full.app.querySelector('[data-act="make-persona"]').attributes['aria-disabled']], ['home', 'true']);
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Maya', role: '', slug: 'default:maya', default: true }], create });
    await h.press('make-persona');
    assert.deepEqual([h.body.dataset.screen, Boolean(h.app.querySelector('.intro'))], ['make', true]);
    // Every disability the server takes, from the list the CLI reads too, and None.
    const { default: options } = await import('../extension/walks/persona-options.json', { with: { type: 'json' } });
    assert.deepEqual(h.acts().filter((act) => act.startsWith('need-')), ['none', ...options.disabilities].map((key) => `need-${key}`));
    // A phone, and one disability, each pressed straight away: the one chosen, picked again, goes back to none.
    await h.press('device-phone');
    for (const key of ['low-vision', 'low-vision', 'blind', 'low-vision']) await h.press(`need-${key}`);
    assert.deepEqual(['device-phone', 'need-low-vision', 'need-blind'].map((act) => h.app.querySelector(`[data-act="${act}"]`).attributes['aria-pressed']), ['true', 'true', 'false']);
    h.app.querySelector('textarea').value = '  A night-shift nurse who books shifts on her phone.  ';
    await h.press('make');
    assert.deepEqual(h.sent.filter((m) => m.account === 'create'), [{ account: 'create', description: 'A night-shift nurse who books shifts on her phone.', device: 'phone', disability: 'low-vision' }]);
    if (create.ok) {
      assert.deepEqual(h.acts().filter((act) => act !== 'make'), ['confirm'], 'Confirm is the only way on');
      const traits = h.app.querySelector('.traits').attributes;
      assert.deepEqual([traits['data-device'], traits['data-disability']], ['phone', 'low-vision'], 'the made persona shows what was picked');
      await h.press('confirm');
      assert.deepEqual([h.body.dataset.screen, h.app.querySelector('[data-act="pick-0"]').attributes['aria-pressed']], ['home', 'true'], 'first in the grid, picked');
      h.app.querySelector('textarea').value = 'Book a shift.';
      await h.press('send');
      assert.deepEqual(h.sent.filter((m) => m.account === 'plan').map((m) => m.persona), [{ mine: 'rosa' }], 'the new persona is the one picked');
    } else {
      assert.ok(h.app.querySelector('[role="alert"]'), 'it says why');
      assert.equal(h.app.querySelector('textarea').value, 'A night-shift nurse who books shifts on her phone.');
    }
  });
}

// Catches the intro starting over on a redraw (the person's apps arriving), or carrying on from last time when the screen opens again.
test('the persona intro carries on through a redraw and starts over when Create a persona opens again', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: Date.now() });
  const hold = {};
  let answer;
  hold.apps = new Promise((resolve) => { answer = resolve; });
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Maya', role: '', slug: 'default:maya', default: true }], apps: { ok: true, apps: [] }, hold });
  // How long until the last face comes in.
  const lastFace = () => parseInt(h.app.querySelectorAll('img.intro-pic').at(-1).attributes.style.split(':')[1], 10);
  await h.press('make-persona');
  const start = lastFace();
  t.mock.timers.tick(3000);
  answer();
  for (let n = 0; n < 5; n += 1) await tick();
  assert.equal(lastFace(), start - 3000);
  await h.press('back');
  await h.press('make-persona');
  assert.equal(lastFace(), start);
});

// Catches the box under the intro shown (and pressable) while the intro plays, never coming back, or held back where
// motion is reduced, from the start or from partway through.
for (const reduced of ['never', 'from the start', 'partway']) {
  test(`Create a persona's box waits out the intro, reduced motion ${reduced}`, async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: Date.now() });
    const motion = { matches: reduced === 'from the start', changed: [] };
    globalThis.matchMedia = () => ({ get matches() { return motion.matches; }, addEventListener: (_, listener) => motion.changed.push(listener) });
    t.after(() => { delete globalThis.matchMedia; });
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Maya', role: '', slug: 'default:maya', default: true }] });
    const held = () => 'inert' in h.app.querySelector('.box').attributes;
    await h.press('make-persona');
    t.mock.timers.tick(3000);
    if (reduced === 'partway') { assert.equal(held(), true); motion.matches = true; for (const listener of motion.changed) listener(); }
    t.mock.timers.tick(12000);
    assert.deepEqual([Boolean(h.app.querySelector('.intro')), held()], [true, reduced === 'never']);
    t.mock.timers.tick(5000);
    assert.equal(held(), false, 'the intro over, the box is within reach');
  });
}

// Catches a persona just made keeping its letter after the server has drawn its photo: the panel never asked again.
test('the side panel asks for the personas again until each of the person’s own has its face, swaps it in where the letter was, and stops', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const photo = 'data:image/jpeg;base64,/9j/AAAA';
  const maya = { name: 'Maya', role: '', slug: 'default:maya', default: true, face: photo };
  const wait = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 5; n += 1) await tick(); };
  const asks = (h) => h.sent.filter((m) => m.account === 'personas').length;
  const faces = (h, slug) => h.app.querySelectorAll('span.face').filter((node) => node.attributes['data-face'] === slug).map((node) => [String(node.attributes.style).includes(`url("${photo}")`), node.children.length]);

  const personas = [maya];
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas, create: { ok: true, persona: { name: 'Nora', role: 'Night nurse', slug: 'nora', mine: true } } });
  await h.press('make-persona');
  h.app.querySelector('textarea').value = 'A night-shift nurse checking HR forms on break.';
  await h.press('make');
  const made = asks(h);
  const about = () => h.app.querySelector('.hero[data-slug="nora"]')?.children.find((node) => node.className === 'about')?.textContent;
  assert.deepEqual([faces(h, 'nora'), about()], [[[false, 1]], 'Night nurse'], 'Confirm shows the letter while the photo is drawn, and the role until the profile comes');
  // The create answers no profile; the list asked for the face carries it (the full one the server drafted).
  personas[1] = { ...personas[1], about: 'Works nights; checks forms on a phone between rounds.' };
  const hero = h.app.querySelector('.hero[data-slug="nora"]');
  await wait(3000);
  assert.deepEqual([asks(h), faces(h, 'nora'), h.sent.filter((m) => m.account === 'personas').at(-1).faceless, about(), h.app.querySelector('.hero[data-slug="nora"]') === hero], [made + 1, [[false, 1]], ['nora'], personas[1].about, true], 'a list without the face is asked for again, with only the faceless one’s face, and its profile shows in place');
  personas[1] = { ...personas[1], face: photo };
  await wait(6000);
  const confirm = h.app.querySelector('[data-act="confirm"]');
  assert.deepEqual([asks(h), faces(h, 'nora'), h.app.querySelector('[data-act="confirm"]')], [made + 2, [[true, 0]], confirm], 'the photo is swapped in, nothing redrawn');
  await h.press('confirm');
  const homeAbout = () => h.app.querySelector('.who-about[data-slug="nora"]')?.attributes['data-full'];
  assert.deepEqual([faces(h, 'nora'), String(h.app.querySelector('[data-act="pick-0"]').children[0].attributes.style).includes(photo), homeAbout()], [[], true, ' works nights; checks forms on a phone between rounds.'], 'the home’s tile wears the photo, its persona line the profile');
  await wait(60_000);
  assert.equal(asks(h), made + 2, 'every own persona has a face: no more asks');

  // An own persona whose photo never comes: four asks, then none, a list that doesn't come included; and none once the panel leaves the home.
  const down = Promise.reject(new Error('down'));
  down.catch(() => undefined);
  for (const [label, leave, expected] of [['stays home', null, 4], ['the list fails', 'fail', 4], ['opens History', 'history', 0]]) {
    const hold = {};
    const home = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Rosa', role: '', slug: 'rosa', mine: true }, maya], hold });
    const loaded = asks(home);
    if (leave === 'fail') hold.personas = down;
    else if (leave) await home.press(leave);
    for (const ms of [3000, 6000, 12000, 20000, 60_000]) await wait(ms);
    assert.equal(asks(home) - loaded, expected, label);
  }
});

// Catches production's first read (4 Dec, alpha): the defaults came before the server had drawn them, and their letters
// stayed for good, as only the person's own were asked for again.
test('the side panel asks again for the defaults’ faces the server hadn’t drawn yet, and swaps them in', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const photo = 'data:image/jpeg;base64,/9j/BBBB';
  const wait = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 5; n += 1) await tick(); };
  // Mira is an app's persona: slugs repeat across apps, so hers is never asked for again (nor painted from another list).
  const personas = [{ name: 'Maya', role: '', slug: 'default:maya', default: true }, { name: 'Daniel', role: '', slug: 'default:daniel', default: true }, { name: 'Mira', role: '', slug: 'mira' }];
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas });
  const asked = () => h.sent.filter((m) => m.account === 'personas');
  const painted = (slug) => h.app.querySelectorAll('span.face').some((node) => node.attributes['data-face'] === slug && String(node.attributes.style).includes(photo));
  const loaded = asked().length;
  personas[0] = { ...personas[0], face: photo };
  personas[1] = { ...personas[1], face: photo };
  await wait(3000);
  assert.deepEqual([asked().length - loaded, asked().at(-1).faceless, 'url' in asked().at(-1), painted('default:maya'), painted('default:daniel')], [1, ['default:maya', 'default:daniel'], false, true, true], 'asked once, with no address, for the defaults alone');
  for (const ms of [6000, 12000, 20000, 60_000]) await wait(ms);
  assert.equal(asked().length - loaded, 1, 'every face in: no more asks');
});

// Six personas or fewer (+ the seventh tile): four to a row, larger. More: five to a row.
for (const [people, rows] of [[3, [4]], [4, [3, 2]], [5, [3, 3]], [6, [4, 3]], [7, [5, 3]]]) {
  test(`the side panel's grid of ${people} personas and the + is rows of ${rows.join(' and ')}`, async () => {
    const personas = Array.from({ length: people }, (_, i) => ({ name: `P${i}`, role: '', slug: `p${i}` }));
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas });
    const drawn = h.app.querySelectorAll('.cast-row');
    assert.deepEqual([drawn.map((row) => row.children.length), drawn.at(-1).children.at(-1).attributes['data-act']], [rows, 'make-persona']);
  });
}

// The tab's address decides whose personas: an app's, or the six defaults. Make a persona's link opens a modal of the
// person's apps: an app's own cast (without the defaults) becomes the grid, first picked, and stays for that address.
// A local address always has the six defaults: the app is for that pick only, and one kept there before is ignored.
for (const [site, kept] of [['https://tidy.example', true], ['http://127.0.0.1:5190', false], ['http://hr.test:3000', false]]) {
  test(`the side panel asks for the personas of ${site}, uses an app’s personas there once chosen, and ${kept ? 'keeps' : 'does not keep'} that choice`, async () => {
    const maya = { name: 'Maya', role: '', slug: 'default:maya', default: true };
    const tidy = { workspace: 'acme', repo: 'tidy', app: 'web', name: 'Tidy' };
    const cast = [maya, { name: 'Mira', role: '', slug: 'mira', app: tidy }, { name: 'Alex', role: '', slug: 'alex', app: tidy }];
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [maya], apps: { ok: true, apps: [tidy] }, cast, url: `${site}/` });
    assert.equal(h.sent.find((m) => m.account === 'personas').url, site);
    await h.press('make-persona');
    await h.press('from-app');
    await h.press('apps');
    await h.press('app-0');
    assert.deepEqual(h.sent.at(-1), { account: 'personas', app: { workspace: 'acme', repo: 'tidy', app: 'web' } });
    assert.equal(h.app.querySelectorAll('span.cast-one').length, 2, 'the app’s own cast, not the defaults');
    await h.press('use-these');
    assert.deepEqual([h.body.dataset.screen, h.app.querySelector('[data-act="pick-0"]').attributes['aria-label'], h.app.querySelector('[data-act="pick-0"]').attributes['aria-pressed']], ['home', 'Mira', 'true']);
    h.app.querySelector('textarea').value = 'Add a to-do.';
    await h.press('send');
    assert.deepEqual(h.sent.filter((m) => m.account === 'plan').map((m) => m.persona), [{ own: 'mira', app: tidy }], 'an app persona goes with its app');
    assert.equal(Boolean(h.local.appForSite?.[site]), kept);
    // The next panel on this address, with that app kept for it (from before, on a local one): its personas, or the defaults.
    const next = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [maya], cast, appForSite: { [site]: tidy }, url: `${site}/` });
    assert.deepEqual([next.app.querySelector('[data-act="pick-0"]').attributes['aria-label'], next.sent.some((m) => m.account === 'personas' && m.app)], kept ? ['Mira', true] : ['Maya', false]);
  });
}

// "Use a persona from your app" is there only once an app of the person's has personas of its own: not while the apps
// come, not with no apps, not with apps that have none (the six defaults are not theirs).
for (const [what, apps, cast, shown] of [
  ['no apps', [], [], false],
  ['apps with no personas', [{ workspace: 'acme', repo: 'tidy', app: 'web', name: 'Tidy' }, { workspace: 'acme', repo: 'tidy', app: 'admin', name: 'Admin' }], [{ name: 'Maya', role: '', slug: 'default:maya', default: true }], false],
  ['an app with personas', [{ workspace: 'acme', repo: 'tidy', app: 'web', name: 'Tidy' }], [{ name: 'Mira', role: '', slug: 'mira', app: { workspace: 'acme', repo: 'tidy', app: 'web' } }], true],
]) {
  test(`Make a persona offers an app's personas ${shown ? 'for' : 'not for'} ${what}`, async () => {
    const hold = {};
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Maya', role: '', slug: 'default:maya', default: true }], apps: { ok: true, apps }, cast, hold });
    let answer;
    hold.apps = new Promise((resolve) => { answer = resolve; });
    await h.press('make-persona');
    assert.equal(h.acts().includes('from-app'), false, 'not while the apps come');
    answer();
    for (let n = 0; n < 5; n += 1) await tick();
    assert.deepEqual([h.acts().includes('from-app'), h.sent.filter((m) => m.account === 'personas' && m.app).length], [shown, apps.length]);
  });
}

// At the limit of their own, an app's personas are still there to pick: the + opens Make a persona with the app's
// option and no way to make one; with no app that has personas, the + stays greyed.
for (const [what, apps, cast, open] of [
  ['an app with personas', [{ workspace: 'acme', repo: 'tidy', app: 'web', name: 'Tidy' }], [{ name: 'Mira', role: '', slug: 'mira', app: { workspace: 'acme', repo: 'tidy', app: 'web' } }], true],
  ['no app with personas', [{ workspace: 'acme', repo: 'tidy', app: 'web', name: 'Tidy' }], [], false],
]) {
  test(`at the limit of their own, the + ${open ? 'opens' : 'stays greyed'} with ${what}`, async () => {
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: ['rosa', 'theo', 'june'].map((slug) => ({ name: slug, role: '', slug, mine: true })), apps: { ok: true, apps }, cast });
    for (let n = 0; n < 5; n += 1) await tick();
    assert.equal(h.app.querySelector('[data-act="make-persona"]').attributes['aria-disabled'], open ? undefined : 'true');
    await h.press('make-persona');
    for (let n = 0; n < 5; n += 1) await tick();
    // At the limit there is no box to write in, so no intro asking for one.
    assert.deepEqual([h.body.dataset.screen, h.acts().includes('from-app'), h.acts().includes('make'), Boolean(h.app.querySelector('[data-state="full"]')), Boolean(h.app.querySelector('.intro'))],
      open ? ['make', true, false, true, false] : ['home', false, false, false, false]);
  });
}

// The waveform reads the mic beside the speech recognition: its stream and frame loop end on Stop and on Send.
// Make a persona has the same mic: its words fill the make box, not the task box, and Create ends it.
test('the side panel’s mic opens a stream for the waveform while listening, ends it on Stop, Send and Create, and fills the box it was pressed in', async () => {
  const mic = { opened: 0, stopped: 0, frames: 0, cancelled: 0, closed: 0 };
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }], mic });
  const waves = () => h.app.querySelectorAll('.wave').length;
  const say = async (transcript) => { mic.heard.onresult({ results: [Object.assign([{ transcript }], { isFinal: true })] }); await tick(); };
  await h.press('mic');
  await tick();
  assert.deepEqual([waves(), mic.opened, mic.frames > 0], [1, 1, true]);
  await say('Add a to-do');
  assert.equal(h.app.querySelector('textarea').value, 'Add a to-do');
  await h.press('mic');
  assert.deepEqual([waves(), mic.stopped, mic.cancelled, mic.closed], [0, 1, 1, 1], 'Stop: the stream, the frames and the context end');
  await h.press('mic');
  await tick();
  h.app.querySelector('textarea').value = 'Add a to-do.';
  await h.press('send');
  assert.deepEqual([mic.opened, mic.stopped, mic.closed], [2, 2, 2], 'Send ends it too');
  await h.press('make-persona');
  await h.press('mic');
  await tick();
  assert.deepEqual([h.body.dataset.screen, waves(), h.acts().includes('make')], ['make', 1, true], 'the make box listens beside Create');
  await say('A night-shift nurse');
  assert.equal(h.app.querySelector('textarea').value, 'A night-shift nurse');
  await h.press('make');
  assert.deepEqual([mic.opened, mic.stopped, h.sent.find((m) => m.account === 'create')?.description], [3, 3, 'A night-shift nurse'], 'Create ends it and sends the words heard');
  await h.press('back');
  assert.equal(h.app.querySelector('textarea').value, 'Add a to-do.', 'the task box keeps its own words');
});

test('a walk that ended with no results page to open offers the way home', async () => {
  const h = await sidePanel({ view: STUBS.stopped, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  assert.deepEqual([h.body.dataset.screen, h.acts().includes('results')], ['end', false]);
  await h.press('home');
  assert.equal(h.body.dataset.screen, 'home');
});

// The steps as the server lands them after a No: that deed and each one after it marked `no`; a deed the walk could not
// ask about marked `held`, which is not a No.
for (const [label, marks, named] of [['said No at step 2', { 2: 'no', 3: 'no' }, 2], ['could not ask at step 2', { 2: 'held' }, null]]) {
  test(`the side panel’s ending names the step only for a No: ${label}`, async () => {
    const { reduce } = await import('../extension/walks/view.js');
    const steps = [1, 2, 3].map((n) => ({ type: 'step', step: { n, did: marks[n] ? 'Didn’t click “Delete”' : 'Clicked “Add”', said: '', ...(marks[n] ? { refused: marks[n] } : {}) } }));
    const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, ...steps, { type: 'finish', outcome: { finished: false, issues: [] } }].reduce(reduce, STUBS.waiting);
    const h = await sidePanel({ view: ended, status: signedIn, tab: 7 });
    const line = h.app.querySelector('p.line')?.textContent;
    if (named) assert.ok(line.includes(`step ${named}`));
    else assert.equal(line, undefined);
  });
}

// Catches a walk held too long told in the panel as a dropped connection: the server's last word says why it ended,
// the socket closing after it changes nothing, and its results stay one press away, their count settling as any end's does.
test('the side panel says a walk held too long ended for that, with its results', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { reduce } = await import('../extension/walks/view.js');
  const { COPY } = await import('../extension/walks/panel/copy.js');
  const replayUrl = 'https://impeccable.reviews/app/tidy/outings/o-1';
  const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, { type: 'finish', outcome: { finished: false, issues: [] }, replayUrl, failed: 'held-too-long' }, { type: 'fail', reason: 'connection' }].reduce(reduce, STUBS.waiting);
  const row = { id: 'o-1', task: 'Add a to-do', persona: { name: 'Mira' }, at: 1, url: replayUrl, repo: null, outcome: 'done', issues: 2, ending: 'partway' };
  const h = await sidePanel({ view: ended, status: signedIn, tab: 7, handoff: { outing: 'o-1' }, journeys: { ok: true, journeys: [row] } });
  const said = () => [h.body.dataset.screen, h.body.dataset.reason, h.app.querySelector('p.err')?.textContent, h.app.querySelector('[data-act="results"]')?.attributes['data-issues']];
  assert.deepEqual(said(), ['end', 'held-too-long', COPY.failed['held-too-long'], '0']);
  t.mock.timers.tick(3000);
  for (let n = 0; n < 5; n += 1) await tick();
  assert.deepEqual(said(), ['end', 'held-too-long', COPY.failed['held-too-long'], '2'], 'settled: its count, in place');
});

// Catches a journey Chrome dropped ending as "got partway" with no reason, and no way to try again or write to us.
test('the side panel says Chrome dropped a journey, with the same task again and the support form', async () => {
  const { reduce } = await import('../extension/walks/view.js');
  const { COPY } = await import('../extension/walks/panel/copy.js');
  const replayUrl = 'https://impeccable.reviews/app/tidy/outings/o-1';
  const dropped = { type: 'finish', outcome: { finished: false, issues: [] }, replayUrl, failed: 'walk-paused' };
  assert.equal(reduce(STUBS.waiting, dropped).failure?.reason, 'walk-paused', 'before its tab opened');
  const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, dropped].reduce(reduce, STUBS.waiting);
  const h = await sidePanel({ view: ended, status: signedIn, tab: 7, personas: [{ name: 'Mira', role: 'A buyer', slug: 'mira' }] });
  assert.equal([...h.app.querySelector('div.stuck').nodes()].map((node) => node.textContent).join(''), COPY.failed['walk-paused'].replaceAll('\n', ''));
  await h.press('write');
  assert.equal(h.opened.at(-1)?.url, `${replayUrl}#support`);
  await h.press('again');
  assert.equal(h.app.querySelector('textarea')?.value, STUBS.waiting.workflow.goal);
  // No page of its own to write from: the way home sits beside Try again.
  const pageless = await sidePanel({ view: reduce(STUBS.waiting, { ...dropped, replayUrl: null }), status: { ...signedIn, noApp: true }, tab: 7 });
  assert.deepEqual([...pageless.app.querySelector('div.pair').nodes()].map((node) => node.attributes?.['data-act']).filter(Boolean), ['again', 'home']);
});

// Catches (REN-2331): the delighted face on a walk whose persona didn't get through.
for (const [label, outcome, mood, heading] of [['got through', { finished: true, issues: [] }, 'delighted', / got through\.$/], ['with friction', { finished: true, issues: [{ n: 1 }] }, 'confident', / got through, with friction\.$/], ['got partway', { finished: false, issues: [] }, 'confused', / got partway\.$/], ['ran out of time', { finished: false, issues: [], outOfTime: true }, 'confused', / ran out of time\.$/],
  // The server's ending wins over what the panel would work out; one it doesn't know is read as before.
  ['ran out of time, by the server', { finished: false, issues: [], ending: { outcome: 'out-of-time' } }, 'confused', / ran out of time\.$/],
  ['said No, by the server', { finished: true, issues: [], ending: { outcome: 'said-no' } }, 'confused', / got partway\.$/],
  ['got stuck, by the server', { finished: false, issues: [], ending: { outcome: 'stuck' } }, 'frustrated', / got stuck\.$/],
  ['got through, by an ending it doesn\u2019t know', { finished: true, issues: [], ending: { outcome: 'some-day' } }, 'delighted', / got through\.$/]]) {
  test(`the side panel's ending shows ${mood} when the persona ${label}`, async () => {
    const { reduce } = await import('../extension/walks/view.js');
    const ended = [{ type: 'opened', name: 'Mira', tab: 7 }, { type: 'finish', outcome }].reduce(reduce, STUBS.waiting);
    const h = await sidePanel({ view: ended, status: signedIn, tab: 7 });
    assert.equal(h.app.querySelector('div.end')?.querySelector('span.face')?.attributes['data-mood'], mood);
    assert.match(h.app.querySelector('div.end')?.querySelector('[role="status"]')?.textContent ?? '', heading);
  });
}

// No walk running: never a dead end. Scan leads, as the popup's did (the panel is the whole extension in Chrome).
// Signed out, the panel signs in and then shows the personas; with no account, the detector alone. The cog is on each.
for (const [label, status, offers] of [
  ['signed out', { ok: true, available: true, signedIn: false }, ['sign-in']],
  // Before launch (the server's impeccable_sign_in_open off, missing or unread): no sign-in prompt and no Pro line.
  ['a server not offering sign-in', { ok: true, available: false }, []],
  // The server says who has Impeccable Pro: without it, the same home of tools, its Journeys tile Get Pro, then Get Pro or
  // another account, and no personas asked for.
  ['signed in to an account the server says has no Pro', { ok: true, available: true, signedIn: true, pro: false }, ['out-get-pro', 'another-account']],
]) {
  test(`with no walk running, the side panel offers ${offers.join(' and ') || 'only Scan'}: ${label}`, async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout', 'Date'] });
    const h = await sidePanel({ view: STUBS['signed-out'], status, signIn: { ...signedIn, ok: true }, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
    // Signed out, the home of tools (locked 4 December 2026): its four tools, Journeys' Sign in with Pro, and no Scan
    // until Slop check is opened.
    const tools = ['signed-out', 'not-pro'].includes(h.body.dataset.screen) ? ['out-slop', 'out-squint', 'out-notan', 'out-align', 'out-heat'] : [];
    assert.deepEqual(h.acts(), ['settings', ...tools, ...offers]);
    if (!tools.length) assert.equal(h.app.querySelector('section[id="panel-scan"]')?.hidden, false, 'Scan is on the screen');
    if (offers[0] === 'out-get-pro') {
      assert.deepEqual([h.body.dataset.screen, h.sent.some((m) => m.account === 'personas')], ['not-pro', false]);
      // The Journeys tile opens the checkout as Get Pro does, and the home stays.
      await h.press('out-get-pro');
      assert.deepEqual([h.sent.filter((m) => m.account === 'get-pro').length, h.body.dataset.screen], [1, 'not-pro']);
      // Its tools open as signed out: Align check, then Back to the home.
      await h.press('out-align');
      assert.equal(h.app.querySelector('.out-hd')?.textContent, 'Align check');
      await h.press('out-back');
      assert.ok(h.acts().includes('out-get-pro'), 'back on the home of tools');
      const asked = (panel) => panel.sent.filter((m) => m.account === 'status').length;
      const wait = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 5; n += 1) await tick(); };
      const shown = asked(h);
      await h.switchTo(2);
      await h.navigate('https://impeccable.reviews/app/-/account?tab=plan');
      assert.equal(asked(h), shown + 1, 'back from another tab, or the tab gone elsewhere: asked again, once in 2 s');
      await wait(2000);
      await h.change({ status: 'loading', url: 'https://impeccable.reviews/app/-/account' }, 0);
      assert.equal(asked(h), shown + 2);
      await h.press('another-account');
      assert.deepEqual([h.sent.filter((m) => m.account === 'get-pro' || m.account === 'sign-out').map((m) => m.account), h.body.dataset.screen], [['get-pro', 'sign-out'], 'signed-out']);
      const out = asked(h);
      await wait(60_000);
      assert.equal(asked(h), out, 'signed out, the account is not asked again');
      // Paid in the checkout's tab, the panel left open: within a moment it has Pro, with no reopening.
      const paying = { ...status };
      const p = await sidePanel({ view: STUBS['signed-out'], status: paying, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
      await p.press('out-get-pro');
      await p.press('out-get-pro');
      const first = asked(p);
      await wait(5000);
      assert.deepEqual([asked(p) - first, p.body.dataset.screen], [1, 'not-pro'], 'asked again once, however often pressed');
      // A Scan walk meanwhile: no asking while it runs, and again once it is over.
      await p.show(STUBS.walking);
      await wait(5000);
      assert.deepEqual([asked(p) - first, p.body.dataset.screen], [1, 'walking']);
      await p.show(undefined);
      await wait(5000);
      assert.deepEqual([asked(p) - first, p.body.dataset.screen], [2, 'not-pro']);
      // The server out of reach for a moment (no word on Pro), asked on a timer or another tab: still no Pro, still asking.
      delete paying.pro;
      await wait(5000);
      await p.switchTo(3);
      assert.deepEqual([asked(p) - first, p.body.dataset.screen], [4, 'not-pro']);
      paying.pro = true;
      await wait(5000);
      assert.deepEqual([p.body.dataset.screen, p.sent.some((m) => m.account === 'personas'), p.acts().includes('send')], ['home', true, true]);
      const done = asked(p);
      await wait(60_000);
      assert.equal(asked(p), done, 'with Pro, no more asking');
      return;
    }
    if (!offers.includes('sign-in')) return;
    await h.press('sign-in');
    assert.ok(h.sent.some((m) => m.account === 'sign-in'), 'the extension’s own sign-in');
    // "You're connected" with the email and nothing to press, for a moment; then the home.
    const moment = (panel) => [panel.body.dataset.screen, panel.app.querySelector('b[data-email]')?.textContent, panel.acts()];
    assert.deepEqual(moment(h), ['connected', signedIn.email, []]);
    t.mock.timers.tick(2000);
    assert.deepEqual([h.body.dataset.account, h.body.dataset.screen, h.acts().includes('send')], ['signed-in', 'home', true]);
    // Signed in from the popup, which the sign-in window closed: the panel opened next says it too, once.
    const next = await sidePanel({ view: STUBS.idle, status: signedIn, connected: true, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
    assert.deepEqual([moment(next), next.session.connected], [['connected', signedIn.email, []], undefined]);
    // A comped plan's line ("Pro, on us") stays in the account menu, not on "You're connected".
    const comped = await sidePanel({ view: STUBS.idle, status: { ...signedIn, planLine: 'Pro, on us' }, connected: true, personas: [] });
    assert.equal(comped.body.dataset.screen, 'connected');
    assert.doesNotMatch(words(comped.body), /on us/);
  });
}

// `hold`: the account's answer, then its personas', each released by the test.
test('the side panel shows only the quiet mark until the account and its personas are known', async () => {
  const release = {};
  const hold = Object.fromEntries(['status', 'personas'].map((ask) => [ask, new Promise((done) => { release[ask] = done; })]));
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }], hold });
  const drawn = () => [h.body.dataset.screen, h.body.querySelectorAll('.opening').length, h.acts().filter((act) => !['scan', 'history', 'settings'].includes(act))];
  assert.deepEqual(drawn(), ['loading', 1, []], 'the account still coming');
  release.status();
  for (let n = 0; n < 5; n += 1) await tick();
  assert.deepEqual(drawn(), ['home', 1, []], 'its personas still coming');
  release.personas();
  for (let n = 0; n < 5; n += 1) await tick();
  assert.deepEqual([h.body.dataset.screen, h.body.querySelectorAll('.opening').length, h.acts().includes('send')], ['home', 0, true]);
});

// The account lives in the panel: the cog opens it under itself, never the options page in a window of its own.
test('the side panel’s cog opens the account in the panel: the email, a way to report a problem, and Sign out, which signs out', async () => {
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  const cog = () => h.app.querySelector('[data-act="settings"]');
  await h.press('settings');
  assert.deepEqual([cog().attributes['aria-expanded'], h.app.querySelector('b[data-email]')?.textContent, h.opened], ['true', signedIn.email, []]);
  await h.press('settings');
  assert.deepEqual([cog().attributes['aria-expanded'], h.acts().includes('sign-out')], ['false', false], 'a second press closes it');
  await h.press('settings');
  assert.deepEqual(h.acts().filter((act) => act === 'help' || act === 'sign-out'), ['help', 'sign-out'], 'the way to report a problem, above Sign out');
  // A new issue on the public repository: the extension's version, nothing of the person or their journeys.
  const issue = () => { const at = new URL(h.opened.at(-1).url); return [`${at.origin}${at.pathname}`, [...at.searchParams.keys()], at.searchParams.get('body').includes('9.9.9'), at.href.includes(signedIn.email)]; };
  await h.press('help');
  assert.deepEqual([issue(), h.opened.at(-1).active, cog().attributes['aria-expanded'], h.acts().includes('help')], [['https://github.com/pbakaus/impeccable/issues/new', ['body'], true, false], true, 'false', false], 'it opens a new issue in a tab and closes');
  h.opened.length = 0;
  await h.press('settings');
  await h.press('sign-out');
  assert.deepEqual([h.sent.filter((m) => m.account === 'sign-out'), h.body.dataset.screen, h.opened], [[{ account: 'sign-out' }], 'signed-out', []]);
  // Signed out, the same cog: Report an issue alone, for someone who can't sign in.
  await h.press('settings');
  assert.deepEqual([h.body.dataset.screen, h.acts().filter((act) => ['your-personas', 'help', 'sign-out', 'scan', 'history'].includes(act)), h.app.querySelector('b[data-email]')], ['signed-out', ['help'], null]);
  await h.press('help');
  assert.deepEqual([issue(), cog().attributes['aria-expanded']], [['https://github.com/pbakaus/impeccable/issues/new', ['body'], true, false], 'false']);
});

// What the persona typed in, said at the end: the fields it knows, and never as if that list were whole when it may not
// be (focus that moved as it typed; Greptile on #1960).
test('the end says the fields the persona typed in, and that there may be others when it may have missed some', async () => {
  const { COPY } = await import('../extension/walks/panel/copy.js');
  assert.equal(COPY.end.leftTyped('Mira', ['Email', '']), 'Mira typed in “Email” and another field. The page may still save that text.');
  assert.equal(COPY.end.leftTyped('Mira', ['Email'], true), 'Mira typed in “Email” and maybe other fields. The page may still save that text.');
});

// Paul's try of the guard chain (8 Dec): the sites his agent may always use were only behind a right-click. Signed in
// with Pro, the cog opens Options, where they're kept; signed out, or without Pro, it offers nothing of the kind.
test('the side panel’s cog opens the sites your agent may use, signed in with Pro only', async () => {
  const pro = await sidePanel({ view: STUBS.idle, status: { ...signedIn, pro: true } });
  await pro.press('settings');
  await pro.press('agent-sites');
  assert.deepEqual([pro.opened, pro.acts().includes('agent-sites')], [['options'], false], 'Options opens and the menu closes');
  const without = await sidePanel({ view: STUBS.idle, status: { ...signedIn, pro: false } });
  if (without.acts().includes('settings')) await without.press('settings');
  assert.equal(without.acts().includes('agent-sites'), false, 'no Pro');
  const out = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: true, signedIn: false } });
  await out.press('settings');
  assert.equal(out.acts().includes('agent-sites'), false, 'signed out');
});

test('Options shows the sites your agent may always use even before there are any, and says how one is added', async () => {
  const page = await optionsPage(() => PRODUCTION_STATUS);
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual([page.el('agent-sites').hidden, page.el('agent-sites-label').textContent, page.el('agent-sites-none').hidden, page.el('agent-sites-none').textContent],
    [false, 'Sites your agent may always use', false, 'None yet. Your agent asks you the first time it uses a site.']);
});

// Before Pro too, in every state of Scan: a page no extension can read has no other way to report it.
for (const [label, status, shown, called] of [
  // What people see before launch: the cog may not say there is an account.
  ['no account', { ok: true, available: false }, 'terminal', 'Help'],
  ['no Pro', { ...signedIn, pro: false }, 'not-pro', 'Account'],
]) {
  test(`with ${label}, the side panel’s cog holds Report an issue alone`, async () => {
    const h = await sidePanel({ view: STUBS['signed-out'], status, url: 'chrome://extensions/' });
    const cog = () => h.app.querySelector('[data-act="settings"]');
    const before = h.acts();
    assert.deepEqual([h.body.dataset.screen, cog().attributes.title, cog().attributes['aria-label'], cog().attributes['aria-expanded']], [shown, called, called, 'false']);
    await h.press('settings');
    const menu = h.app.querySelector('div[id="account-menu"]');
    assert.deepEqual([cog().attributes['aria-expanded'], menu.attributes['aria-label'], menu.children.map((each) => words(each))], ['true', called, ['Report an issue']]);
    if (shown === 'terminal') assert.doesNotMatch(words(h.app), /account|\bPro\b|sign.?in/i);
    await h.navigate('https://other.example/');
    assert.equal(cog().attributes['aria-expanded'], 'true', 'the page going elsewhere leaves it open');
    await h.press('help');
    const at = new URL(h.opened.at(-1).url);
    assert.deepEqual([`${at.origin}${at.pathname}`, [...at.searchParams], h.opened.length], ['https://github.com/pbakaus/impeccable/issues/new', [['body', 'Extension version: 9.9.9\n\n']], 1]);
    assert.deepEqual([cog().attributes['aria-expanded'], h.acts()], ['false', before], 'and it closes');
  });
}

// Your personas, from the cog: their own with Remove, the six without (the owner hasn't decided). Remove asks in its own
// row; No or Escape puts the row back, Yes removes it, here and from the home's grid.
test('the side panel’s Your personas removes only their own, after Are you sure, and the grid loses it', async () => {
  const own = [{ name: 'Rosa', role: 'A nurse', slug: 'rosa', mine: true }, { name: 'Theo', role: 'A shift lead', slug: 'theo', mine: true }];
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [...own, { name: 'Maya', role: 'A student', slug: 'default:maya', default: true }] });
  await h.press('settings');
  assert.deepEqual(h.acts().filter((act) => ['your-personas', 'help', 'sign-out'].includes(act)), ['your-personas', 'help', 'sign-out'], 'above Report an issue');
  await h.press('your-personas');
  const rows = () => h.app.querySelectorAll('li.yours-row').map((row) => `${row.attributes['data-slug']}:${row.attributes['data-state']}`);
  const removes = () => h.acts().filter((act) => act.startsWith('remove-'));
  const focused = () => document.activeElement?.attributes['data-act'];
  assert.deepEqual([h.body.dataset.screen, rows(), removes(), h.sent.at(-1)], ['personas', ['rosa:mine', 'theo:mine', 'default:maya:default'], ['remove-rosa', 'remove-theo'], { account: 'personas' }], 'asked with no page: their own, then the six');
  await h.press('remove-theo');
  assert.deepEqual([rows(), removes(), focused()], [['rosa:mine', 'theo:sure', 'default:maya:default'], ['remove-rosa'], 'sure-no']);
  await h.press('sure-no');
  assert.deepEqual([rows()[1], focused()], ['theo:mine', 'remove-theo'], 'No: the row as it was');
  await h.press('remove-theo');
  for (const listener of h.app.querySelector('li[data-state="sure"]').listeners.keydown) listener({ key: 'Escape' });
  assert.deepEqual([rows()[1], focused(), h.sent.some((m) => m.account === 'remove')], ['theo:mine', 'remove-theo', false], 'Escape counts as No');
  await h.press('remove-theo');
  await h.press('sure-yes');
  assert.deepEqual([h.sent.filter((m) => m.account === 'remove'), rows(), focused()], [[{ account: 'remove', slug: 'theo' }], ['rosa:mine', 'default:maya:default'], 'remove-rosa']);
  await h.press('back');
  assert.deepEqual([h.body.dataset.screen, h.acts().filter((act) => act.startsWith('pick-')).map((act) => h.app.querySelector(`[data-act="${act}"]`).attributes['aria-label'])], ['home', ['Rosa', 'Maya']]);
});

test('Back leaves a plan still coming, and a plan asked for before it never shows in place of the next', async () => {
  const answers = [];
  const hold = {};
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }], plan: { ok: true, plan: { id: 'p-1', risky: false, steps: [{ text: 'Open it', risky: false }] } }, hold });
  const settle = async () => { for (let n = 0; n < 5; n += 1) await tick(); };
  for (const task of ['Add a to-do.', 'Delete a to-do.']) {
    hold.plan = new Promise((done) => { answers.push(done); });
    const box = h.app.querySelector('textarea');
    box.value = task;
    await h.press('send');
    assert.equal(h.body.dataset.screen, 'planning');
    if (answers.length === 1) { await h.press('back'); assert.equal(h.body.dataset.screen, 'home'); }
  }
  answers[0]();
  await settle();
  assert.equal(h.body.dataset.screen, 'planning', 'the first task’s plan is not the second’s');
  answers[1]();
  await settle();
  assert.equal(h.body.dataset.screen, 'plan');
});

// Catches a plan spent after the person left: the early one failed, and Send's own was still asked for (Greptile, #1970).
test('Back while the early plan is still coming asks for no other when that one fails', async (t) => {
  for (const back of [true, false]) {
    let answer;
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }], plan: { ok: false }, hold: { plan: new Promise((done) => { answer = done; }) } });
    const asked = () => h.sent.filter((m) => m.account === 'plan').map((m) => Boolean(m.early));
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const box = h.app.querySelector('textarea');
    box.value = 'Find the prices.';
    for (const listener of box.listeners.input) listener({ target: box });
    t.mock.timers.tick(1200);
    t.mock.timers.reset();
    assert.deepEqual(asked(), [true], 'asked while the person pauses');
    await h.press('send');
    if (back) await h.press('back');
    answer();
    for (let n = 0; n < 8; n += 1) await tick();
    assert.deepEqual(asked(), back ? [true] : [true, false]);
  }
});

// History, beside the cog: the account worker's `journeys`, the dots while they come. A row opens its journey's page in a new tab; Back goes home.
test('the side panel’s History opens from the top row, a row opens its journey in a new tab, and Back goes home', async () => {
  const { HISTORY } = await import('../extension/walks/panel/stub.js');
  let answer;
  const hold = { journeys: new Promise((done) => { answer = done; }) };
  const mira = [{ name: 'Mira', role: '', slug: 'mira' }];
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: mira, journeys: { ok: true, journeys: HISTORY }, hold });
  await h.press('history');
  assert.deepEqual([h.body.dataset.screen, h.app.querySelectorAll('span.dots').length, h.app.querySelectorAll('button.hist-row').length], ['history', 1, 0], 'the dots while they come');
  answer();
  for (let n = 0; n < 3; n += 1) await tick();
  assert.deepEqual([h.app.querySelectorAll('button.hist-row').map((row) => row.attributes['data-outcome']), h.sent.filter((m) => m.account === 'journeys').length], [HISTORY.map((j) => j.outcome), 1]);
  await h.press('journey-1');
  assert.deepEqual(h.opened, [{ url: HISTORY[1].url, active: true }]);
  await h.press('back');
  assert.equal(h.body.dataset.screen, 'home');
  // None: the way to start one. None read is not none: Try again, which asks again, or Sign in again when the sign-in is gone.
  for (const [journeys, offer] of [[{ ok: true, journeys: [] }, null], [{ ok: false, why: 'journeys' }, 'retry'], [{ ok: false, why: 'signed-out' }, 'sign-in']]) {
    const empty = await sidePanel({ view: STUBS.idle, status: signedIn, personas: mira, journeys });
    await empty.press('history');
    assert.deepEqual([empty.app.querySelectorAll('span.dots').length, empty.app.querySelectorAll('button.hist-row').length, ['start-one', 'retry', 'sign-in'].filter((act) => empty.acts().includes(act))], [0, 0, [offer ?? 'start-one']]);
    if (!offer) { await empty.press('start-one'); assert.equal(empty.body.dataset.screen, 'home'); }
    if (offer !== 'retry') continue;
    await empty.press('retry');
    for (let n = 0; n < 3; n += 1) await tick();
    assert.deepEqual([empty.sent.filter((m) => m.account === 'journeys').length, empty.acts().includes('retry')], [2, true]);
  }
  // A journey still going reads as one.
  const listed = { ok: true, journeys: [{ ...HISTORY[0], outcome: 'running', issues: 0 }] };
  const going = await sidePanel({ view: STUBS.idle, status: signedIn, personas: mira, journeys: listed });
  await going.press('history');
  assert.deepEqual(going.app.querySelectorAll('button.hist-row').map((row) => row.attributes['data-outcome']), ['running']);
  // Catches an open History left stale by a journey started elsewhere (an agent, the terminal) that ran in this browser.
  listed.journeys = [{ ...HISTORY[0], outcome: 'issues', issues: 1 }];
  await going.show({ ...STUBS.walking, tab: 7 });
  await going.show({ ...STUBS.walking, tab: 7, state: 'done' });
  for (let n = 0; n < 3; n += 1) await tick();
  assert.deepEqual([going.body.dataset.screen, going.app.querySelectorAll('button.hist-row').map((row) => row.attributes['data-outcome']), going.sent.filter((m) => m.account === 'journeys').length], ['history', ['issues'], 2]);
  // Catches the end sharing a request asked before it: that answer can't have the result, so it's asked again after.
  let reads = 0;
  let late;
  const asked = await sidePanel({ view: STUBS.idle, status: signedIn, personas: mira, journeys: { ok: true, get journeys() { reads += 1; return reads === 1 ? HISTORY.slice(1) : HISTORY; } }, hold: { journeys: new Promise((done) => { late = done; }) } });
  await asked.press('history');
  await asked.show({ ...STUBS.walking, tab: 7 });
  await asked.show({ ...STUBS.walking, tab: 7, state: 'done' });
  late();
  for (let n = 0; n < 3; n += 1) await tick();
  assert.deepEqual([asked.app.querySelectorAll('button.hist-row').map((row) => row.attributes['data-outcome']), asked.sent.filter((m) => m.account === 'journeys').length], [HISTORY.map((j) => j.outcome), 2]);
});

// Catches History working out how a journey ended on its own when the server says it: a No read as its issues.
test('History says how a journey ended by the server’s ending when it sends one', async () => {
  const { HISTORY } = await import('../extension/walks/panel/stub.js');
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }], journeys: { ok: true, journeys: [{ ...HISTORY[0], outcome: 'issues', issues: 1, ending: 'said-no', repo: 'acme/web', reviewIncomplete: true }, { ...HISTORY[0], outcome: 'issues', issues: 1, ending: null, repo: null }] } });
  await h.press('history');
  for (let n = 0; n < 3; n += 1) await tick();
  const said = h.app.querySelectorAll('span.hist-end').map((row) => row.textContent);
  assert.ok(said[0].startsWith('You said No') && said[1].includes('found 1 issue'), said.join(' | '));
  // Which repository each ran on, as the terminal's list names it; one on the person's own site names none.
  assert.deepEqual(h.app.querySelectorAll('.hist-row').map((row) => row.querySelectorAll('span.hist-repo').map((r) => r.textContent)), [['acme/web'], []]);
  // One whose review didn't finish says so, as the terminal and agents do: its count is the walk's own.
  assert.deepEqual(h.app.querySelectorAll('.hist-row').map((row) => row.querySelectorAll('[data-review]').length), [1, 0]);
});

// Catches the plan outliving the account: it came back to the next sign-in, with no persona to draw it (Greptile, #1970).
test('signing out while a plan is being made drops it: the next sign-in starts at the home', async () => {
  for (const when of ['before', 'during']) {
    let answer;
    const h = await sidePanel({ view: STUBS.idle, status: signedIn, signIn: { ...signedIn, ok: true }, personas: [{ name: 'Mira', role: '', slug: 'mira' }], plan: { ok: true, plan: { id: 'p-1', risky: false, steps: [{ text: 'Look', risky: false }] } }, hold: { plan: new Promise((done) => { answer = done; }) } });
    h.app.querySelector('textarea').value = 'Find the prices.';
    await h.press('send');
    assert.equal(h.body.dataset.screen, 'planning');
    await h.press('settings');
    const { sendMessage } = globalThis.chrome.runtime;
    // The plan's answer can also come while the server is being told to sign out.
    if (when === 'during') globalThis.chrome.runtime.sendMessage = async (message) => { if (message.account === 'sign-out') { answer(); for (let n = 0; n < 5; n += 1) await tick(); } return sendMessage(message); };
    await h.press('sign-out');
    for (let n = 0; n < 8; n += 1) await tick();
    globalThis.chrome.runtime.sendMessage = sendMessage;
    if (when === 'before') answer();
    for (let n = 0; n < 5; n += 1) await tick();
    assert.equal(h.body.dataset.screen, 'signed-out', when);
    await h.press('sign-in');
    for (let n = 0; n < 8; n += 1) await tick();
    assert.ok(['connected', 'home'].includes(h.body.dataset.screen), `${when}: ${h.body.dataset.screen}`);
  }
});

// Align check, opened from the home of tools: it checks the tab in front at once.
const OUT = { ok: true, available: true, signedIn: false };
const CHECKED = { ok: true, rows: [], missed: [], url: 'https://tidy.example/' };
const FAILED = { ok: false, why: 'page' };
const settled = async () => { for (let n = 0; n < 5; n += 1) await tick(); };
const checks = (h) => h.sent.filter((m) => m.action === 'check').map((m) => m.tabId);
const openAlign = async (check, options = {}) => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, check, ...options });
  await h.press('out-align');
  await settled();
  h.state = () => h.app.querySelector('div.out-align').children[0].dataset.state;
  return h;
};

// Catches it checking the tab just left: pressed while a tab switch is still being looked up (Greptile, #1709).
test('Align check checks its panel’s own tab alone, even with another in front before the panel has heard', async () => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, check: CHECKED });
  assert.deepEqual(checks(h), [], 'nothing is checked before the press');
  h.moveFront(2, 'https://other.example/');
  await h.press('out-align');
  await settled();
  assert.deepEqual(checks(h), [], 'not the other tab');
  await h.switchTo(2, 'https://other.example/');
  await settled();
  assert.deepEqual(checks(h), []);
  await h.switchTo(1, 'https://tidy.example/');
  await settled();
  assert.deepEqual(h.sent.filter((m) => m.action === 'check'), [{ action: 'check', tabId: 1, design: false }], 'its own tab, back in front');
});

// The side panel is its tab's alone (background toolbar.js): another tab in front hides it, and nothing a check drew stays.
test('another tab in front takes each check off the page and draws on no other; back on its tab, it is on again as it was', async () => {
  const tabs = (h, action) => h.sent.filter((m) => m.action === action).map((m) => m.tabId);
  const align = await openAlign(CHECKED);
  await align.switchTo(2, 'https://other.example/');
  await settled();
  assert.deepEqual([checks(align), align.sent.filter((m) => m.action === 'align-clear').at(-1)?.tabId], [[1], 1]);
  await align.switchTo(1, 'https://tidy.example/');
  await settled();
  assert.deepEqual([checks(align), align.state()], [[1, 1], 'clean']);

  const focused = await sidePanel({ view: STUBS['signed-out'], status: OUT, focusCheck: { ok: true, tones: [70, 160] } });
  await focused.press('out-notan');
  await focused.switchTo(2, 'https://other.example/');
  await settled();
  assert.deepEqual([focused.ports.map((port) => [port.id, port.held]), tabs(focused, 'focus')], [[[1, false]], [1]]);
  await focused.switchTo(1, 'https://tidy.example/');
  await settled();
  assert.deepEqual([focused.ports.map((port) => [port.id, port.held]), tabs(focused, 'focus'), focused.ports[1].looks.at(-1).view], [[[1, false], [1, true]], [1, 1], 'notan']);

  const heated = await heatMap();
  await heated.switchTo(2, 'https://other.example/');
  await settled();
  assert.deepEqual([heated.ports.map((port) => [port.id, port.held]), tabs(heated, 'heat-open')], [[[1, false]], [1]]);
  await heated.switchTo(1, 'https://tidy.example/');
  await settled();
  assert.deepEqual([heated.ports.map((port) => [port.id, port.held]), heated.state()], [[[1, false], [1, true]], 'drawn']);
});

test('Align check says why it couldn’t check a page, and offers no Copy there', async () => {
  for (const [why, said] of [['page', 'Couldn’t check this page.'], ['timeout', 'This page took too long to check. Check again once it has loaded.']]) {
    const h = await openAlign({ ok: false, why });
    assert.deepEqual([h.app.querySelector('.align-hd').textContent, h.acts().filter((act) => act.startsWith('check'))], [said, ['check-again']]);
  }
});

// Catches it keeping a part it couldn't finish because the page was still arriving under it.
test('Align check runs once more when the page loads while it is checked and cuts a part short', async () => {
  const answers = [];
  const h = await openAlign(() => new Promise((done) => answers.push(done)));
  await h.reload();
  answers[0]({ ...CHECKED, missed: ['optical'] });
  await settled();
  assert.deepEqual([answers.length, h.state()], [2, 'checking']);
  answers[1]({ ...CHECKED, missed: ['optical'] });
  await settled();
  assert.deepEqual([answers.length, h.state()], [2, 'clean'], 'once per load, then what did run');
});

test('Align check runs again on each visit, and its marks leave the page with it: going back, or the panel closing', async () => {
  const h = await openAlign(CHECKED);
  await h.press('out-back');
  assert.deepEqual([h.sent.at(-1).action, h.app.querySelectorAll('div.out-align').length], ['align-clear', 0]);
  await h.press('out-align');
  await settled();
  assert.equal(checks(h).length, 2);
  h.close();
  assert.equal(h.sent.at(-1).action, 'align-clear');
});

// A check tries as a new address commits, when the page may not answer yet. Catches that failure staying on the screen.
test('Align check that fails on a page still loading shows as at work and tries once more when it has loaded', async () => {
  const answers = [CHECKED, FAILED, CHECKED];
  const h = await openAlign(() => answers.shift());
  await h.navigate('https://tidy.example/next');
  await settled();
  assert.deepEqual([h.state(), checks(h)], ['checking', [1, 1]]);
  await h.loaded();
  await settled();
  assert.deepEqual([h.state(), checks(h)], ['clean', [1, 1, 1]]);
});

test('Align check tries once a load, a reload too, not as the page moves its #fragment, and not once left', async () => {
  const h = await openAlign(FAILED);
  for (const section of ['one', 'two']) { await h.navigate(`https://tidy.example/#${section}`); await h.loaded(); }
  await settled();
  assert.deepEqual([h.state(), checks(h).length], ['failed', 1]);
  await h.reload();
  await settled();
  assert.deepEqual([h.state(), checks(h).length], ['failed', 2]);
  await h.press('out-back');
  await h.reload();
  await settled();
  assert.equal(checks(h).length, 2);
});

test('Squint test and Notan test each hold their own look on the page, the page as it is, and nothing once left', async () => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: true, signedIn: false }, focusCheck: { ok: true, tones: [70, 160] } });
  await h.press('out-squint');
  const looks = () => h.ports.map((port) => [port.name, port.id, port.held, port.looks.map((look) => look.view)]);
  const heading = () => [h.app.querySelectorAll('.fc-goal').map((each) => `${each.tagName} ${each.querySelector('em').textContent}`), h.app.querySelectorAll('.out-hd').length];
  // No title: the question is the heading, and No leads to what to do (their marked words; the stand-in keeps no bare text).
  assert.deepEqual([looks(), heading()], [[['impeccable-focus', 1, true, ['squint']]], [['H1 main message', 'H2 notice first'], 0]]);
  assert.deepEqual(['focus-squint', 'focus-notan'].map((act) => h.acts().includes(act)), [false, false], 'no switch between the looks');
  await h.press('focus-off');
  assert.deepEqual([h.ports[0].looks.at(-1).view, h.app.querySelector('[data-act="focus-off"]').textContent], [null, 'Turn check back on']);
  await h.press('focus-off');
  assert.equal(h.ports[0].looks.at(-1).view, 'squint', 'back to its look');
  assert.deepEqual([h.ports.length, h.sent.filter((m) => m.action === 'focus').length, h.sent.some((m) => String(m.action).startsWith('views'))], [1, 1, false], 'one hold, one capture, no picture laid over');
  await h.press('out-back');
  assert.deepEqual([h.ports[0].held, h.ports.length, h.acts().includes('out-squint')], [false, 1, true]);
  // Notan test, after Squint test: Notan, with its cut-offs.
  await h.press('out-notan');
  assert.deepEqual([h.ports.length, h.ports[1].looks, heading()[0]], [2, [{ view: 'notan', tones: [70, 160] }], ['H1 main button', 'H2 main button']]);
});

/** What the box under a check says: what to click, or what was and what comes next, with its button. */
const asked = (h) => [...h.app.querySelector('.fc-next').nodes()].filter((node) => ['B', 'P', 'BUTTON', 'SMALL'].includes(node.tagName) && node.textContent).map((node) => node.textContent);
const clipboard = (fails = false) => { const copied = []; navigator.clipboard = { async writeText(text) { if (fails) throw new Error('no'); copied.push(text); } }; return copied; };

test('Squint test asks for a click on the page, then says what was picked, with a request to copy', async () => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, focusCheck: { ok: true, tones: [70, 160] } });
  await h.press('out-squint');
  const [port] = h.ports;
  assert.deepEqual(asked(h), ['Click on your page.']);
  const pick = { kind: 'Button', text: 'See the lamps', selector: 'button.buy', now: '140 × 44px' };
  await port.tell({ look: 'squint', pick });
  assert.deepEqual(asked(h), ['Button', '“See the lamps”', 'Ask your agent to make this the first thing people notice.', 'Copy for your agent']);
  const copied = clipboard();
  await h.press('focus-copy');
  assert.deepEqual([copied.length, copied[0].split('\n').slice(0, 3), asked(h).slice(2)], [1, ['Page: https://tidy.example/', 'Element: button.buy (Button “See the lamps”)', 'Now: 140 × 44px'], ['Now paste it into your agent.', 'Copied']]);
  clipboard(true);
  await h.press('focus-copy');
  assert.equal(asked(h)[2], 'Couldn’t copy it. Try again.');
  // A pick for the other look is kept for its own screen, not shown here.
  await port.tell({ look: 'notan', pick: { ...pick, text: 'Buy' } });
  assert.deepEqual(asked(h).slice(1, 3), ['“See the lamps”', 'Ask your agent to make this the first thing people notice.']);
  await h.press('focus-clear');
  assert.deepEqual([port.looks.at(-1), asked(h)], [{ clear: 'squint' }, ['Click on your page.']]);
  await h.press('focus-off');
  assert.deepEqual(asked(h), ['Click on your page.', 'Turn the check back on to pick something.']);
});

// Heat map: the panel holds it on the page and asks for the scores; the page says what is pointed at and picked.
const heatMap = async (options = {}) => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, heat: { ok: true }, ...options });
  await h.press('out-heat');
  const mark = (cls) => { const node = h.app.querySelector(`span.${cls}`); return node.classList.contains('on') ? node.style.left : null; };
  return Object.assign(h, { ring: () => mark('hm-ring'), pin: () => mark('hm-pin'), works: () => h.sent.filter((m) => m.action === 'heat').length, state: () => h.app.querySelector('.out-body').children[0].dataset.state });
};
const strong = (t, more = {}) => ({ kind: 'Button', text: 'Buy', selector: 'button.buy', now: '', t, color: [1, 2, 3], ...more });

test('Heat map is on as it opens; pointing slides a ring along the bar, and a click pins it and says how it stands', async () => {
  const h = await heatMap();
  const [port] = h.ports;
  assert.deepEqual([h.ports.length, port.name, port.looks, h.state(), h.works(), h.sent.some((m) => m.action === 'views')], [1, 'impeccable-heat', [{ on: true }], 'drawn', 1, false]);
  assert.deepEqual([asked(h), h.ring(), h.pin()], [['Click on your page.'], null, null]);
  await port.tell({ over: { t: 0.5, color: [1, 2, 3] } });
  assert.deepEqual([h.ring(), h.pin()], ['calc(13px + (100% - 26px) * 0.500)', null]);
  // The two cut-offs, from both sides.
  for (const [t, says] of [[0.34, 'It blends in right now. Ask your agent to help it stand out.'], [0.35, 'It’s in the middle. Ask your agent to help it stand out more.'], [0.59, 'It’s in the middle. Ask your agent to help it stand out more.'], [0.6, 'It already stands out. Ask your agent to keep the rest calmer.']]) {
    await port.tell({ pick: strong(t) });
    assert.deepEqual([t, asked(h), h.pin()], [t, ['Button', '“Buy”', says, 'Copy for your agent'], `calc(13px + (100% - 26px) * ${t.toFixed(3)})`]);
  }
  const copied = clipboard();
  await h.press('heat-copy');
  assert.deepEqual([copied[0].split('\n')[2], /already stands out/.test(copied[0]), asked(h).at(-1)], ['How much it stands out on this screen: 60 of 100', true, 'Copied']);
  await port.tell({ pick: strong(0.7) });
  assert.equal(asked(h).at(-1), 'Copied', 'the same thing at another score, as the page scrolls');
  await h.press('heat-clear');
  assert.deepEqual([port.looks.at(-1), h.pin(), asked(h)[0]], [{ clear: true }, null, 'Click on your page.']);
  const how = h.app.querySelector('a.hm-how');
  assert.deepEqual([how.attributes.href, how.attributes.target], ['https://impeccable.style/heat-map', '_blank']);
  await h.press('out-back');
  assert.deepEqual([port.held, h.acts().includes('out-heat')], [false, true]);
});

test('Squint test, Notan test and Heat map each ask, with no title, and end on their own Did you know? card', async () => {
  const { COPY } = await import('../extension/walks/panel/copy.js');
  for (const [tool, why] of [['squint', COPY.focus.squint.why], ['notan', COPY.focus.notan.why], ['heat', COPY.heat.why]]) {
    const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, heat: { ok: true }, focusCheck: { ok: true, tones: [70, 160] } });
    await h.press(`out-${tool}`);
    const [card, ...more] = h.app.querySelectorAll('section.fc-know');
    assert.deepEqual([more.length, card.children[0].textContent, card.querySelector('strong').textContent, card.querySelector('a').attributes.href, card.querySelector('p').textContent], [0, 'Did you know?', why.fact, why.link, why.ours], tool);
    const order = h.app.querySelector('div.fc').children.map((node) => node.className);
    assert.deepEqual(order.filter((name) => !/fc-goal|btn/.test(name)), ['fc-flow', 'fc-next', ...(tool === 'heat' ? ['hm-key'] : []), 'fc-know'], `${tool}: after the box, and Heat map’s bar`);
    assert.equal(h.app.querySelectorAll('.out-hd').length, 0, `${tool}: the question is the heading`);
  }
});

test('Show original page turns Heat map off without working out what is not seen, and back on where the page is now', async () => {
  const h = await heatMap();
  const moved = () => h.message({ action: 'views-moved' }, { id: 'ext', tab: { id: 1 } });
  await moved();
  assert.equal(h.works(), 2, 'the page moved: worked out again');
  await h.press('heat-off');
  assert.deepEqual([h.ports[0].looks.at(-1), h.app.querySelector('[data-act="heat-off"]').textContent, asked(h)[1]], [{ on: false }, 'Turn heat map back on', 'Turn the heat map back on to pick something.']);
  await moved();
  assert.equal(h.works(), 2);
  await h.press('heat-off');
  assert.deepEqual([h.ports[0].looks.at(-1), h.works(), h.ports.length], [{ on: true }, 3, 1]);
});

test('Heat map waits out Chrome’s limit on captures, says so when it can’t be made, and Try again makes it', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const wait = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 5; n += 1) await tick(); };
  const answers = [{ ok: false, why: 'capture' }, { ok: true }];
  const h = await heatMap({ heat: () => answers.shift() ?? { ok: false, why: 'draw' } });
  assert.deepEqual([h.state(), h.works()], ['drawing', 1]);
  await wait(550);
  assert.deepEqual([h.state(), h.works()], ['drawn', 2]);
  await h.message({ action: 'views-moved' }, { id: 'ext', tab: { id: 1 } });
  for (let n = 0; n < 4; n += 1) await wait(550);
  assert.deepEqual([h.state(), h.works(), h.ports[0].held, h.app.querySelector('div.hm-none').children[0].textContent], ['failed', 6, false, 'Couldn’t make a heat map of this page']);
  answers.push({ ok: true });
  await h.press('heat-again');
  assert.deepEqual([h.state(), h.ports.length], ['drawn', 2]);
});

test('Heat map goes to the next page, not to another tab in front, and starts on the first page it can read', async (t) => {
  const watching = [];
  globalThis.MutationObserver = class { constructor(callback) { watching.push(callback); } observe() {} };
  t.after(() => { delete globalThis.MutationObserver; });
  const h = await heatMap();
  const detector = async (state) => { h.scanBox.dataset.state = state; for (const callback of watching) callback(); for (let n = 0; n < 5; n += 1) await tick(); };
  await h.ports[0].tell({ pick: strong(0.2) });
  await h.navigate('https://tidy.example/next');
  await h.ports[0].gone();
  assert.equal(h.state(), 'drawing');
  await h.loaded();
  assert.deepEqual([h.state(), h.ports.length, asked(h)[0]], ['drawn', 2, 'Click on your page.']);
  await h.switchTo(2, 'https://other.example/');
  assert.deepEqual([h.ports.map((port) => [port.id, port.held])], [[[1, false], [1, false]]], 'not on another tab');
  await h.switchTo(1, 'https://tidy.example/next');
  assert.deepEqual([h.ports.map((port) => [port.id, port.held])], [[[1, false], [1, false], [1, true]]]);
  await h.navigate('chrome://extensions/');
  await detector('blocked');
  assert.deepEqual([h.ports.at(-1).held, h.app.querySelectorAll('section[id="panel-scan"]').length], [false, 1]);
  await h.navigate('https://tidy.example/');
  await detector('rest');
  await h.loaded();
  assert.deepEqual([h.ports.at(-1).held, h.state()], [true, 'drawn']);
});

test('a panel whose tab was left as it opened still belongs to it: back on that tab, its checks run there', async () => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, check: CHECKED, search: '?tab=1', tab: 2, url: 'https://other.example/' });
  await h.switchTo(1, 'https://tidy.example/');
  await h.press('out-align');
  await settled();
  assert.deepEqual(checks(h), [1]);
});

// The detector in the panel hears of the new tab by itself, before or after the panel does.
for (const first of ['the detector', 'the panel']) {
  test(`a look turned off stays off after a visit to a tab no extension can read, ${first} hearing of each switch first`, async (t) => {
    const watching = [];
    globalThis.MutationObserver = class { constructor(callback) { watching.push(callback); } observe() {} };
    t.after(() => { delete globalThis.MutationObserver; });
    for (const [tool, off] of [['notan', 'focus-off'], ['heat', 'heat-off']]) {
      watching.length = 0;
      const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, focusCheck: { ok: true, tones: [70, 160] }, heat: { ok: true } });
      const detector = async (state) => { h.scanBox.dataset.state = state; for (const callback of watching) callback(); await settled(); };
      const go = async (id, url, state) => { if (first === 'the detector') await detector(state); await h.switchTo(id, url); await settled(); if (first === 'the panel') await detector(state); };
      await h.press(`out-${tool}`);
      await settled();
      await h.press(off);
      const last = () => { const look = h.ports.at(-1).looks.at(-1); return tool === 'heat' ? look.on : look.view; };
      const isOff = last();
      assert.ok(!isOff, `${tool} is off`);
      await go(2, 'chrome://settings/', 'blocked');
      assert.deepEqual([tool, h.ports.some((port) => port.held)], [tool, false]);
      await go(1, 'https://tidy.example/', 'rest');
      assert.deepEqual([tool, h.ports.at(-1).id, h.ports.at(-1).held, last()], [tool, 1, true, isOff]);
    }
  });
}

test('a page that changes its own address is checked once it has had time to draw, not as the page before', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 10_000 });
  const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, check: CHECKED });
  await h.press('out-align');
  const go = async (url) => { await h.change({ status: 'loading', url }, 0); await h.change({ status: 'complete' }, 0); };
  const pass = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 5; n += 1) await tick(); };
  await go('https://tidy.example/two');
  await pass(500);
  await go('https://tidy.example/three');
  await pass(600);
  assert.deepEqual([checks(h).length, h.app.querySelectorAll('[data-state="checking"]').length], [1, 1], 'still at work');
  await pass(200);
  assert.equal(checks(h).length, 2);
  await pass(2000);
  assert.equal(checks(h).length, 2, 'once');
});

for (const found of [true, false]) {
  test(`a check that failed ${found ? 'on its tab' : 'with no tab to be found'} is tried again when its tab comes back to the front`, async () => {
    const rows = { ok: true, rows: [], missed: [], url: 'https://tidy.example/' };
    const tools = { squint: ['focusCheck', 'focus', { ok: true, tones: [70, 160] }], heat: ['heat', 'heat-open', { ok: true }], align: ['check', 'check', rows] };
    for (const [tool, [answers, action, good]] of Object.entries(tools)) {
      let works = false;
      const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, [answers]: () => (works ? good : { ok: false, why: 'origin' }) });
      const { query } = globalThis.chrome.tabs;
      if (!found) globalThis.chrome.tabs.query = async () => [];
      const send = globalThis.chrome.runtime.sendMessage; // the panel's own stand-in always opens Heat map
      if (tool === 'heat') globalThis.chrome.runtime.sendMessage = async (message) => (message.action === 'heat-open' && !works ? (h.sent.push(message), { ok: false }) : send(message));
      await h.press(`out-${tool}`);
      for (let n = 0; n < 5; n += 1) await tick();
      const again = `${{ align: 'check', squint: 'focus' }[tool] ?? tool}-again`;
      const failed = () => h.app.querySelectorAll('[data-state="failed"]').length > 0;
      assert.deepEqual([tool, failed(), h.acts().includes(again)], [tool, true, true]);
      works = true;
      globalThis.chrome.tabs.query = query;
      const tried = h.sent.filter((m) => m.action === action).length;
      await h.switchTo(2, 'https://other.example/');
      for (let n = 0; n < 5; n += 1) await tick();
      assert.equal(h.sent.filter((m) => m.action === action).length, tried, `${tool}: not on another tab`);
      await h.switchTo(1, 'https://tidy.example/');
      for (let n = 0; n < 5; n += 1) await tick();
      assert.deepEqual([tool, failed(), h.sent.filter((m) => m.action === action).at(-1)?.tabId], [tool, false, 1]);
    }
  });
}

// Align check's own page, with the cards as a stand-in that keeps what it was given (the real ones: extension-checks.test.mjs).
const miss = (card, name, say) => ({ kind: card === 'icon' || card === 'corner' ? 'optical' : 'alignment', where: `.${name}`, detail: `${name} is off.`, miss: { card, name: `“${name}”`, say } });
async function alignCheck(t, check, { removed, ...cards } = {}) {
  const drawn = {};
  globalThis.ImpeccableIssueCards = { create: (kind) => ({ render(_, rows, _off, on, gone) { Object.assign(drawn, { groups: kind.group(rows), gone: kind.group(gone), on }); }, letGo() {}, leave() {}, ...cards }), ...(removed ? { removed } : {}) };
  t.after(() => { delete globalThis.ImpeccableIssueCards; });
  const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, check });
  await h.press('out-align');
  return Object.assign(h, { drawn });
}

test('Align check’s page: how many small things to fix, one message for all, and a card for each kind of miss', async (t) => {
  const rows = [miss('side', 'title', '4px too far left'), miss('icon', 'cart', '2px too low'), miss('side', 'note', '3px too far right')];
  const h = await alignCheck(t, { ok: true, rows, missed: [], url: 'https://tidy.example/' });
  assert.equal(h.sent.find((m) => m.action === 'check').design, false, 'without the detector');
  assert.deepEqual(asked(h), ['3 small things to fix', 'One message covers all of them.', 'Copy all 3 for your agent']);
  assert.deepEqual(h.drawn.groups.map(({ label, count, rules }) => [label, count, rules.map(({ name, items }) => [name, items.map((item) => item.label)])]), [
    ['Edges', 2, [['A little too far left or right', ['4px too far left: “title”', '3px too far right: “note”']]]],
    ['Icons and corners', 1, [['Icons a little high or low', ['2px too low: “cart”']]]],
  ]);
  const copied = clipboard();
  await h.press('check-copy');
  assert.deepEqual([copied[0].match(/^\d\. .*$/gm), asked(h).slice(1)], [['1. “title” (4px too far left). title is off.', '2. “cart” (2px too low). cart is off.', '3. “note” (3px too far right). note is off.'], ['Now paste it into your agent.', 'Copied']]);
  await h.drawn.on.onCopy('icon');
  assert.equal(copied[1].includes('title'), false, 'a card’s Copy is its own misses');
  h.drawn.on.onLight('.note', 'held', { index: 2 });
  h.drawn.on.onLight(null);
  assert.deepEqual(h.sent.slice(-2), [{ action: 'align-focus', tabId: 1, index: 2, as: 'held' }, { action: 'align-blur', tabId: 1 }]);
});

// Which are removed, as issue-cards.js keeps it.
const removing = (off = new Set()) => ({ off, async load() {}, has: (check, _url, { id }) => off.has(`${check} ${id}`), async set(check, _url, found, back) { for (const { id } of found) off[back ? 'delete' : 'add'](`${check} ${id}`); } });

test('a miss removed in Align check leaves the list, the number, what is copied and the page, until it is put back', async (t) => {
  const row = (n, card, name, say) => { const one = miss(card, name, say); return { ...one, n, miss: { ...one.miss, id: name } }; };
  const h = await alignCheck(t, { ok: true, rows: [row(1, 'side', 'title', '4px too far left'), row(2, 'side', 'note', '3px too far right')], missed: [], url: 'https://tidy.example/' }, { removed: removing() });
  const marks = () => h.sent.filter((m) => m.action === 'align-marks').at(-1).without;
  const items = (groups = h.drawn.groups) => groups.flatMap(({ rules }) => rules.flatMap((rule) => rule.items));
  const gone = () => items(h.drawn.gone).map((item) => item.label);
  const listed = () => !!h.app.querySelector('.findings-list');
  assert.deepEqual([asked(h)[0], marks()], ['2 small things to fix', []]);
  await h.drawn.on.remove.run([items()[0]]);
  assert.deepEqual([asked(h)[0], items().map((item) => item.label), marks()], ['1 small thing to fix', ['3px too far right: “note”'], [0]]);
  const copied = clipboard();
  await h.press('check-copy');
  assert.equal(copied[0].includes('title'), false);
  await h.drawn.on.remove.run(items());
  assert.deepEqual([asked(h)[0], marks(), items(), gone(), listed()], ['Nothing left to fix', [0, 1], [], ['4px too far left: “title”', '3px too far right: “note”'], true], 'the list stands, for Put back');
  await h.drawn.on.remove.run([h.drawn.gone[0].rules[0].items[1]], 'side', true);
  assert.deepEqual([asked(h)[0], marks(), items().map((item) => item.label), gone()], ['1 small thing to fix', [0], ['3px too far right: “note”'], ['4px too far left: “title”']]);
});

test('Align check says everything lines up only for the parts that ran', async (t) => {
  const all = await alignCheck(t, { ok: true, rows: [], missed: [], url: 'https://tidy.example/' });
  assert.deepEqual(asked(all), ['Everything lines up', 'We checked your edges, icons and corners.']);
  const edges = await alignCheck(t, { ok: true, rows: [], missed: ['optical'], url: 'https://tidy.example/' });
  assert.deepEqual(asked(edges), ['Your edges line up', 'We checked your edges.']);
});

test('Align check and Heat map show the same scanning screen while they work, each in its own words, and it goes once they are done', async (t) => {
  // With matchMedia there, the home's Journeys picture plays for as long as the panel lives: on a clock that ends with this.
  t.mock.timers.enable({ apis: ['setTimeout'] });
  globalThis.matchMedia = () => ({ matches: true });
  globalThis.getComputedStyle = () => ({ opacity: '1' });
  t.after(() => { delete globalThis.matchMedia; delete globalThis.getComputedStyle; });
  for (const [tool, says, answer] of [['align', 'Checking edges, icons and corners', { ok: true, rows: [], missed: [], url: 'https://tidy.example/' }], ['heat', 'Finding what stands out', { ok: true }]]) {
    let done;
    const working = new Promise((resolve) => { done = resolve; });
    const h = await sidePanel({ view: STUBS['signed-out'], status: OUT, animates: true, check: () => working, heat: () => working });
    const seen = () => { const box = h.app.querySelector('div.reading'); return box.classList.contains('on') && box.querySelector('p').textContent; };
    await h.press(`out-${tool}`);
    assert.equal(seen(), says);
    done(answer);
    for (let n = 0; n < 5; n += 1) await tick();
    assert.equal(seen(), false);
  }
});

// Every screen with a way back has the home's top row: the chevron, the site, then the cog.
test('each signed-out check has the chevron, the site and the cog, and its chevron goes home', async () => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: true, signedIn: false }, focusCheck: { ok: true, tones: [70, 160] } });
  for (const tool of ['slop', 'squint', 'notan', 'align', 'heat']) {
    await h.press(`out-${tool}`);
    const row = h.app.querySelector('div.top');
    assert.deepEqual([tool, row.querySelectorAll('[data-act]').map((each) => each.attributes['data-act']), where(h)], [tool, ['out-back', 'settings'], 'tidy.example']);
    await h.press('out-back');
    assert.ok(h.acts().includes(`out-${tool}`));
  }
});

test('on a page no extension can read, each check shows the detector’s Open a web page and asks nothing of the page', async () => {
  for (const tool of ['squint', 'notan', 'align', 'heat']) {
    const h = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: true, signedIn: false }, url: 'chrome://extensions/', focusCheck: { ok: true, tones: [70, 160] } });
    h.scanBox.dataset.state = 'blocked';
    await h.press(`out-${tool}`);
    assert.deepEqual([tool, h.app.querySelectorAll('section[id="panel-scan"]').length, h.sent.filter((m) => ['focus', 'align', 'views'].includes(m.action)), h.ports], [tool, 1, [], []]);
  }
});

// Catches the panel flickering as a page that marks its section in the address scrolls: the home drawn again at each
// section. Chromium sends that move with a status (its own test, internalAnchorNavigated).
test('a page moving its own #fragment draws nothing again on the home', async () => {
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  const home = h.app.children[0];
  await h.navigate('https://tidy.example/#one');
  await h.loaded();
  await h.change({ url: 'https://tidy.example/#two' });
  assert.ok(h.app.children[0] === home, 'the home stays as it was');
  await h.navigate('https://tidy.example/pricing');
  assert.ok(h.app.children[0] !== home, 'another page is drawn');
});

test('an app’s own route in the #fragment is another page: Align check checks it', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 10_000 });
  const h = await openAlign(CHECKED, { url: 'https://tidy.example/#/products' });
  await h.change({ status: 'loading', url: 'https://tidy.example/#/checkout' }, 0);
  await h.change({ status: 'complete' }, 0);
  t.mock.timers.tick(1000);
  await settled();
  assert.equal(checks(h).length, 2);
});

// Catches a tool's screen keeping the site it opened on after the tab moves on, or showing none for a new tab.
for (const [label, move] of [
  ['navigating the same tab', (h) => h.navigate('https://other.example/a')],
  ['a new tab once its address commits', async (h) => { await h.switchTo(2, ''); assert.equal(where(h), '', 'nothing before it commits'); await h.navigate('https://other.example/a'); }],
]) {
  test(`Align check names the active tab’s site after ${label}`, async () => {
    const h = await openAlign(CHECKED);
    assert.equal(where(h), 'tidy.example');
    await move(h);
    assert.equal(where(h), 'other.example');
  });
}

test('the side panel’s first run shows once: Before you start, then the tab group, then the home, and the next panel opens home', async () => {
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, firstRunSeen: false, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  const seen = [h.body.dataset.screen];
  assert.deepEqual(h.app.querySelectorAll('a').map((a) => [a.attributes.href, a.attributes.target]), [['https://app.impeccable.style/privacy', '_blank']], 'the privacy policy opens in a new tab');
  await h.press('got-it');
  seen.push(h.body.dataset.screen);
  await h.press('start-walking');
  seen.push(h.body.dataset.screen);
  assert.deepEqual([seen, h.local.firstRunSeen], [['before', 'tab-group', 'home'], true]);
  const next = await sidePanel({ view: STUBS.idle, status: signedIn, firstRunSeen: h.local.firstRunSeen, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  assert.equal(next.body.dataset.screen, 'home');
});

// REN-2932: the store build carries the account, and signs in against production once the server offers sign-in.
test('the store build’s side panel signs in like the developer build once production offers it', async () => {
  const h = await sidePanel({ view: STUBS.idle, status: signedIn, root: stagedStore(), personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  assert.deepEqual([h.sent.some((m) => m.account === 'status'), h.body.dataset.screen], [true, 'home']);
});

/* ------------------------------ the detector: "Scan is the welcome" (REN-2575) ------------------------------ */

// Every node under `root` of a stub DOM (either harness), and all the words a person could read or hear there.
function* under(root) { for (const kid of root.children ?? []) { if (typeof kid !== 'object') continue; yield kid; yield* under(kid); } }
const words = (root) => [root, ...under(root)].map((n) => [n.textContent, n.attributes?.title, n.attributes?.['aria-label']].filter(Boolean).join(' ')).join(' ');
const RULES = [
  ...[['side-tab', 'Side-tab accent border', 'slop'], ['gradient-text', 'Gradient text', 'slop'], ['ai-color-palette', 'AI color palette', 'slop'],
    ['low-contrast', 'Low contrast text', 'quality'], ['cramped-padding', 'Cramped padding', 'quality']].map(([id, name, category]) => ({ id, name, category, description: '' })),
  ...Array.from({ length: 9 }, (_, i) => ({ id: `rule-${i}`, name: `Rule ${i}`, category: 'quality', description: '' })),
];
const slop = { selector: '.hero h1', findings: [{ name: 'Gradient text', type: 'gradient-text', category: 'slop', detail: 'linear-gradient on text' }] };
const pageWide = { selector: 'body', isPageLevel: true, findings: [{ name: 'Gradient text', type: 'gradient-text', category: 'slop', detail: 'twice on the page' }] };

// Catches a missing id killing the detector silently: popup.js reads these at load, with no guard. Firefox's popup
// alone has the one it guards (`scan-issue`).
test('every id popup.js reads unguarded is in the Firefox popup and in the side panel', () => {
  const ids = [...readFileSync(path.join(SOURCE, 'popup/popup.js'), 'utf8').matchAll(/getElementById\('([\w-]+)'\)(?!\?)/g)].map(([, id]) => id);
  assert.ok(ids.length >= 12);
  for (const page of ['popup/popup.html', 'walks/panel/panel.html']) {
    const html = readFileSync(path.join(SOURCE, page), 'utf8');
    assert.deepEqual(ids.filter((id) => !html.includes(`id="${id}"`)), [], page);
  }
});

test('the detector rests on every open: Scan this page, five real rule names, and how many more', async () => {
  const h = await popup({ initial: { findings: [] }, rules: RULES });
  assert.equal(h.node('panel-scan').dataset.state, 'rest');
  assert.equal(h.node('scan-label').textContent, 'Scan this page');
  assert.deepEqual(h.node('rule-chips').children.map((chip) => chip.textContent), ['Gradient text', 'Side-tab accent border', 'AI color palette', 'Low contrast text', 'Cramped padding', `and ${RULES.length - 5} more`]);
  // The rules file not there: no chips and no count of more, the button all the same.
  const bare = await popup({ initial: { findings: [] } });
  assert.deepEqual([bare.node('panel-scan').dataset.state, bare.node('rule-chips').children.length], ['rest', 0]);
});

test('the detector says it is scanning on the button, then shows what it found, a clean page, or a failure', async () => {
  const h = await popup({ initial: { findings: [] } });
  await h.click('btn-scan');
  assert.deepEqual([h.node('panel-scan').dataset.state, h.node('btn-scan').attributes['aria-busy']], ['scanning', 'true']);
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([]), scanComplete: false });
  assert.equal(h.node('panel-scan').dataset.state, 'scanning', 'nothing yet is not nothing found');
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([]) });
  assert.deepEqual([h.node('panel-scan').dataset.state, h.node('btn-scan').attributes['aria-busy'], h.node('scan-label').textContent], ['clean', 'false', 'Scan again']);
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([finding, slop]) });
  assert.deepEqual([h.node('panel-scan').dataset.state, h.node('count-number').textContent, h.node('copy-label').textContent], ['found', '3', 'Copy for your agent']);
  h.broadcast({ action: 'scan-failed', tabId: 7, message: 'Couldn’t scan this page.' });
  assert.deepEqual([h.node('panel-scan').dataset.state, h.node('scan-error').textContent], ['failed', 'Couldn’t scan this page.']);
});

for (const [label, tab, shown, line] of [
  ['a browser page', { id: 7, url: 'chrome://extensions/', status: 'complete' }, 'blocked', 'Impeccable can’t read this page.'],
  ['a new tab', { id: 7, url: 'chrome://newtab/', status: 'loading' }, 'blocked', 'Impeccable can’t read this page.'],
  ['the Web Store', { id: 7, url: 'https://chromewebstore.google.com/detail/x', status: 'complete' }, 'blocked', 'Impeccable can’t read this page.'],
  ['a tab still loading', { id: 7, url: pageUrl, status: 'loading' }, 'loading', 'The page is still loading.'],
]) {
  test(`the detector says in one line why it can’t scan ${label}`, async () => {
    const h = await popup({ initial: { findings: [] } });
    await h.activate(tab);
    assert.deepEqual([h.node('panel-scan').dataset.state, h.node('scan-error').textContent], [shown, line]);
    if (shown !== 'loading') return;
    h.tab = { ...tab, status: 'complete' };
    h.navigate({ status: 'complete' });
    await tick();
    assert.deepEqual([h.node('panel-scan').dataset.state, h.node('scan-error').textContent], ['rest', '']);
  });
}

// The drawing on a page that is only loading would flash on every load.
test('Open a web page and its drawing show on a page no extension can read, and nowhere else; Report an issue with them in Firefox’s popup, which has no cog', async () => {
  for (const part of [/\.scan-pic/, /\.scan-open/, /\.scan-issue/]) assert.deepEqual(shownIn(part), ['blocked'], String(part));
  const [firefox, panel] = ['popup/popup.html', 'walks/panel/panel.html'].map((page) => readFileSync(path.join(SOURCE, page), 'utf8'));
  for (const html of [firefox, panel]) assert.match(html, /<svg class="scan-pic"[^>]* aria-hidden="true">.*<\/svg>\s*<h2 class="scan-open">Open a web page<\/h2>\s*<p class="scan-line" id="scan-error" role="status"[^>]*><\/p>/);
  assert.match(firefox, /id="scan-error"[^>]*><\/p>\s*<a class="btn scan-issue" id="scan-issue" target="_blank"[^>]*>Report an issue<\/a>/);
  assert.doesNotMatch(panel, /scan-issue|Report an issue/, 'the panel has it in the cog');
  // A new issue on the public repository: the extension's version, nothing of the person or the page, as the cog's way to report a problem has it.
  const h = await popup();
  const at = new URL(h.node('scan-issue').attributes.href);
  assert.deepEqual([`${at.origin}${at.pathname}`, [...at.searchParams]], ['https://github.com/pbakaus/impeccable/issues/new', [['body', 'Extension version: 9.9.9\n\n']]]);
  const [here, cog] = ['popup/popup.js', 'walks/panel/panel.js'].map((file) => readFileSync(path.join(SOURCE, file), 'utf8').match(/`https:\/\/github\.com\/pbakaus\/impeccable\/issues\/new.*`/)?.[0]);
  assert.equal(here, cog);
});

// Catches a single-page app's address change (no load, so no `complete`) leaving the detector waiting for a load.
test('an address change without a load leaves the detector ready to scan', async () => {
  const h = await popup();
  h.tab = { ...h.tab, url: 'https://example.test/next' };
  h.navigate({ url: 'https://example.test/next' });
  await tick();
  assert.deepEqual([h.node('panel-scan').dataset.state, h.node('scan-error').textContent], ['rest', '']);
});

// The side panel stays open from a page no extension can read to one it can: the detector is ready there by itself.
// Events as Chromium sends them (tabs_event_router.cc): a commit is { status: 'loading', url } (no url if the address is
// the same), then one { status: 'complete' }. A frame the page adds after that has the tab `loading` again, silently.
const browserPage = { id: 7, url: 'chrome://extensions/', status: 'complete' };
const site = 'https://site.test/';
const shown = (h) => [h.node('panel-scan').dataset.state, h.node('scan-error').textContent];
const cantScan = ['blocked', 'Impeccable can’t read this page.'];
const stillLoading = ['loading', 'The page is still loading.'];
const ready = ['rest', ''];
const unscanned = { findings: [], url: '', scanComplete: false };
async function onBrowserPage(t, options) {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const h = await popup({ initial: unscanned, ...options });
  await h.activate(browserPage);
  h.deliverState?.(unscanned);
  assert.deepEqual(shown(h), cantScan);
  h.later = async () => { t.mock.timers.tick(1000); await tick(); };
  return h;
}

for (const [label, status] of [['', 'complete'], [', a frame it added still loading', 'loading']]) {
  test(`from a browser page to a website in the same tab, the detector is ready once it has loaded${label}`, async (t) => {
    const h = await onBrowserPage(t);
    h.tab = { id: 7, url: site, status: 'loading' };
    h.navigate({ status: 'loading', url: site });
    assert.deepEqual(shown(h), stillLoading);
    h.navigate({ status: 'complete' });
    h.tab.status = status;
    await tick();
    assert.deepEqual(shown(h), ready);
    h.broadcast({ action: 'navigated', tabId: 7 });
    assert.deepEqual(shown(h), ready);
  });
}

test('from a browser page to a loaded tab, the detector is ready before the worker answers, then shows the tab’s scan', async (t) => {
  const h = await onBrowserPage(t, { deferState: true });
  await h.activate({ id: 8, url: site, status: 'complete' });
  assert.deepEqual(shown(h), ready);
  h.deliverState({ findings: [finding], url: site, scanComplete: true });
  assert.deepEqual(shown(h), ['found', '']);
});

for (const [label, tab, changes, left] of [
  ['a tab still loading', { url: site, status: 'loading' }, [{ status: 'complete' }]],
  ['a tab still loading, its last scan failed', { url: site, status: 'loading' }, [{ status: 'complete' }], { ...unscanned, scanError: 'Snapshot failed' }],
  ['a tab still loading, left as it scanned', { url: site, status: 'loading' }, [{ status: 'complete' }], { ...unscanned, scanning: true }],
  ['a tab still loading, its #fragment moving as it ends', { url: site, status: 'loading' }, [{ status: 'complete', url: `${site}#top` }]],
  ['a tab not yet at its address', { url: '', status: 'loading' }, [{ status: 'loading', url: site }, { status: 'complete' }]],
  ['a tab Chrome had unloaded', { url: site, status: 'unloaded' }, [{ status: 'loading', url: site }, { status: 'complete' }]],
]) {
  test(`from a browser page to ${label}, the detector is ready once it has loaded`, async (t) => {
    const h = await onBrowserPage(t, { initial: (tabId) => (tabId === 8 && left) || unscanned });
    await h.activate({ id: 8, ...tab });
    for (const change of changes) {
      h.tab = { ...h.tab, ...change };
      h.navigate(change);
      if (change.status === 'loading') assert.deepEqual(shown(h), stillLoading);
    }
    await tick();
    assert.deepEqual(shown(h), ready);
  });
}

// No event says that a late frame has loaded, and one that comes while the tab is being looked up isn't heard.
for (const [label, saved, after] of [['', unscanned, ready], [', and shows its scan', { findings: [finding], url: site, scanComplete: true }, ['found', '']]]) {
  test(`a tab found loading is asked again until it has loaded, with no event to say so${label}`, async (t) => {
    const h = await onBrowserPage(t, { initial: (tabId) => (tabId === 8 ? saved : unscanned) });
    await h.activate({ id: 8, url: site, status: 'loading' });
    await h.later();
    assert.deepEqual(shown(h), stillLoading);
    h.tab = { ...h.tab, status: 'complete' };
    await h.later();
    assert.deepEqual(shown(h), after);
    const asked = h.messages.length;
    await h.later();
    assert.equal(h.messages.length, asked, 'not once it has loaded');
  });
}

test('a loaded page is not taken back to loading by a look at the tab from before', async (t) => {
  const h = await onBrowserPage(t);
  await h.activate({ id: 8, url: site, status: 'loading' });
  let release;
  h.queryGate = new Promise((resolve) => { release = resolve; });
  await h.later();
  h.navigate({ status: 'complete' });
  release();
  await tick();
  assert.deepEqual(shown(h), ready);
});

// Catches Scan pressed as the page loads saying so, then going back to ready with nothing scanned. The worker says
// `navigated` before or after the panel hears `complete`; a late frame's load ends with neither.
const scansOf = (h) => h.messages.filter((m) => m.action === 'scan').map((m) => m.tabId);
async function pressedAsItLoads(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const h = await popup({ initial: unscanned });
  h.later = async () => { t.mock.timers.tick(1000); await tick(); };
  h.tab = { id: 7, url: site, status: 'loading' };
  h.navigate({ status: 'loading', url: site });
  await h.click('btn-scan');
  await h.later();
  assert.deepEqual([shown(h), scansOf(h)], [stillLoading, []]);
  return h;
}
const complete = (h) => { h.tab = { ...h.tab, status: 'complete' }; h.navigate({ status: 'complete' }); };
const navigated = (h) => h.broadcast({ action: 'navigated', tabId: 7 });
for (const [label, ends] of [
  ['', [complete]],
  [', the worker’s word after', [complete, navigated]],
  [', the worker’s word before', [navigated, complete]],
  [', loaded again first', [(h) => h.navigate({ status: 'loading' }), complete]],
  [', its #fragment moving', [(h) => h.navigate({ status: 'loading', url: `${site}#top` }), complete]],
  [', with no event to say so', [(h) => { h.tab = { ...h.tab, status: 'complete' }; return h.later(); }]],
]) {
  test(`Scan pressed as the page loads scans it once, when it has loaded${label}`, async (t) => {
    const h = await pressedAsItLoads(t);
    for (const end of ends) await end(h);
    h.broadcast({ action: 'scan-started', tabId: 7 });
    assert.deepEqual([shown(h), scansOf(h)], [['scanning', ''], [7]]);
    h.broadcast({ action: 'findings-updated', tabId: 7, findings: [finding], url: site, scanComplete: true });
    await h.later();
    assert.deepEqual([shown(h), scansOf(h)], [['found', ''], [7]]);
    h.navigate({ status: 'loading' });
    complete(h);
    assert.deepEqual([shown(h), scansOf(h)], [ready, [7]], 'the next load scans nothing by itself');
  });
}

const loadingTab = { id: 7, url: site, status: 'loading' };
const go = (h, url) => { h.tab = { id: 7, url, status: 'loading' }; h.navigate({ status: 'loading', url }); };
for (const [label, leave, after] of [
  ['to another tab and at once back', async (h) => { void h.activate({ id: 8, url: site, status: 'complete' }); await h.activate(loadingTab); }, ready],
  ['to another tab the panel hasn’t heard of yet', (h) => { h.tab = { id: 8, url: site, status: 'loading' }; return h.later(); }, ready],
  ['to another page', (h) => go(h, 'https://site.test/next'), ready],
  ['to another page and back', (h) => { go(h, 'https://site.test/next'); go(h, site); }, ready],
  ['to a browser page', (h) => go(h, browserPage.url), cantScan],
]) {
  test(`Scan pressed as the page loads is forgotten when the person moves ${label}`, async (t) => {
    const h = await pressedAsItLoads(t);
    await leave(h);
    complete(h);
    await h.later();
    assert.deepEqual([shown(h), scansOf(h)], [after, []]);
  });
}

test('from a website to a browser page, the detector says it can’t scan it, in another tab and in the same one', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const h = await popup();
  await h.activate({ ...browserPage, id: 8 });
  assert.deepEqual(shown(h), cantScan);
  await h.activate({ id: 7, url: pageUrl, status: 'complete' });
  assert.deepEqual(shown(h), ['found', ''], 'back on the website, its own scan');
  h.tab = browserPage;
  h.navigate({ status: 'loading', url: browserPage.url });
  assert.deepEqual(shown(h), cantScan);
  h.navigate({ status: 'complete' });
  h.broadcast({ action: 'navigated', tabId: 7 });
  await tick();
  assert.deepEqual(shown(h), cantScan);
});

// Catches the last findings of the page just left, still on their way, leaving Scan this page on a browser page.
test('findings that come late from the page left don’t make a browser page look ready to scan', async () => {
  const h = await popup();
  h.tab = browserPage;
  h.navigate({ status: 'loading', url: browserPage.url });
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state() });
  h.navigate({ status: 'complete' });
  h.broadcast({ action: 'navigated', tabId: 7 });
  await tick();
  assert.deepEqual(shown(h), cantScan);
});

// Chromium sends a move of the #fragment as it sends a load, with a status (its own test, internalAnchorNavigated).
for (const changes of [[{ url: 'https://example.test/page#next' }], [{ status: 'loading', url: 'https://example.test/page#next' }, { status: 'complete' }]]) {
  test(`a scan stays as its page moves its own #fragment${changes[0].status ? ', sent as a load' : ''}, and goes as the page loads again`, async () => {
    const h = await popup();
    for (const change of changes) {
      h.tab = { ...h.tab, ...change };
      h.navigate(change);
      await tick();
      assert.deepEqual([...shown(h), h.node('count-number').textContent], ['found', '', '2']);
    }
    h.navigate({ status: 'loading' });
    h.navigate({ status: 'complete' });
    await tick();
    assert.deepEqual(shown(h), ready);
  });
}

test('the findings list: the whole page’s findings first, then one row per rule, AI tells first, opening to its elements, which outline and scroll on the page', async () => {
  const h = await popup({ initial: state([finding, slop, pageWide]) });
  const list = h.node('findings-list');
  const groups = list.children;
  assert.deepEqual(groups.map((g) => g.dataset.category), ['page', 'slop', 'quality', 'advisory']);
  const rules = [...under(list)].filter((n) => n.className === 'fl-rule');
  assert.deepEqual(rules.map((r) => [r.children[0].children[0].textContent, r.children[0].children[1].textContent]), [['Gradient text', '1'], ['Gradient text', '1'], ['Low contrast', '1'], ['Hard offset shadow', '1']]);
  const [whole, gradient] = rules;
  const [row, elements] = gradient.children;
  assert.deepEqual([row.attributes['aria-expanded'], elements.hidden], ['false', true]);
  row.listeners.click();
  assert.deepEqual([row.attributes['aria-expanded'], elements.hidden], ['true', false]);
  assert.equal(whole.children[0].attributes['aria-expanded'], 'false', 'the same rule in both groups: each row opens by itself');
  const [hero] = elements.children.map((li) => li.children[0]);
  const [page] = whole.children[1].children.map((li) => li.children[0]);
  assert.match(words(page), /twice on the page/);
  assert.match(words(hero), /\.hero h1.*linear-gradient on text/);
  hero.listeners.pointerenter();
  hero.listeners.click();
  hero.listeners.pointerleave();
  assert.deepEqual(JSON.parse(JSON.stringify(h.messages.filter((m) => ['highlight', 'reveal', 'unhighlight'].includes(m.action)))),
    [{ action: 'highlight', tabId: 7, selector: '.hero h1' }, { action: 'reveal', tabId: 7, selector: '.hero h1' }, { action: 'unhighlight', tabId: 7 }]);
  assert.equal(page.tagName, 'DIV', 'a page-wide finding has nothing to point at');
  // REN-2889: the rule's page on impeccable.style, opened in a tab of its own.
  const learn = [...under(elements)].find((n) => n.className === 'fl-learn');
  assert.deepEqual([learn.textContent, learn.attributes.href, learn.attributes.target], ['What this is', 'https://impeccable.style/slop/gradient-text/', '_blank']);
  // Opened rules stay open as the scan's results update.
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([finding, slop, pageWide]) });
  const again = [...under(h.node('findings-list'))].filter((n) => n.className === 'fl-rule');
  assert.deepEqual(again.slice(0, 2).map((rule) => rule.children[0].attributes['aria-expanded']), ['false', 'true']);
});

// Catches the page staying spotlit after the popup closes on a focused finding (Greptile, #1711).
test('the findings list takes its outline off the page when the popup or panel closes', async () => {
  const h = await popup({ initial: state([finding]) });
  const rule = [...under(h.node('findings-list'))].find((n) => n.className === 'fl-rule');
  rule.children[0].listeners.click();
  rule.children[1].children[0].children[0].listeners.focus();
  h.windowEvent('pagehide');
  assert.deepEqual(h.messages.filter((m) => ['highlight', 'unhighlight'].includes(m.action)).map((m) => m.action), ['highlight', 'unhighlight']);
});

// Catches keyboard focus lost when a scan's results update the list (Greptile, #1711).
test('the findings list keeps keyboard focus on the same row when results update', async () => {
  const h = await popup({ initial: state([finding, slop]) });
  const rows = () => [...under(h.node('findings-list'))].filter((n) => n.className === 'fl-head');
  rows()[1].focus();
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([finding, slop]) });
  assert.equal(h.document.activeElement, rows()[1]);
  assert.equal(h.document.activeElement.children[0].textContent, 'Low contrast');
  // The rule's page link too (REN-2889): focus on it survives an update.
  rows()[0].listeners.click();
  const learn = () => [...under(h.node('findings-list'))].find((n) => n.className === 'fl-learn');
  learn().focus();
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([finding, slop]) });
  assert.equal(h.document.activeElement, learn());
});

// Catches a results update replaying an element row's outline on the page as focus comes back to it (Greptile, #1711).
test('focus coming back to an element row after an update does not outline it again', async () => {
  const h = await popup({ initial: state([finding]) });
  const elementRow = () => [...under(h.node('findings-list'))].find((n) => n.className === 'fl-el');
  [...under(h.node('findings-list'))].find((n) => n.className === 'fl-head').listeners.click();
  elementRow().focus();
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([finding]) });
  assert.equal(h.document.activeElement, elementRow(), 'focus is back on the row');
  assert.equal(h.messages.filter((m) => m.action === 'highlight').length, 1, 'outlined once, by the person, not again by the update');
});

// The DevTools pane's preferences live in the detector now (REN-2575): a rule turned off from its row, Settings for the rest.
const rescans = (h) => h.messages.filter((m) => m.action === 'disabled-rules-changed').length;

test('an opened rule ends with Turn this rule off, which turns it off and scans again', async () => {
  const h = await popup({ initial: state([finding, slop]), sync: { disabledRules: ['tiny-text'] } });
  const gradient = [...under(h.node('findings-list'))].find((n) => n.className === 'fl-rule');
  gradient.children[0].listeners.click();
  const mute = [...under(gradient.children[1])].find((n) => n.className === 'fl-mute');
  assert.equal(mute.textContent, 'Turn this rule off');
  await mute.listeners.click();
  await tick();
  assert.deepEqual(h.sync.disabledRules, ['tiny-text', 'gradient-text']);
  assert.equal(rescans(h), 1);
});

test('Settings opens under the list: Longest line and the blur switch, each change saved and scanned again', async () => {
  const h = await popup({ initial: state([finding]) });
  assert.equal(h.node('scan-prefs').hidden, true, 'closed at first');
  h.click('btn-settings');
  assert.deepEqual([h.node('scan-prefs').hidden, h.node('btn-settings').attributes['aria-expanded']], [false, 'true']);
  assert.deepEqual([h.node('line-80').attributes['aria-checked'], h.node('line-120').attributes['aria-checked'], h.node('blur-switch').attributes['aria-checked']], ['true', 'false', 'true']);
  await h.click('line-120');
  await tick();
  assert.equal(h.sync.lineLengthMode, 'lax');
  assert.deepEqual([h.node('line-80').attributes['aria-checked'], h.node('line-120').attributes['aria-checked']], ['false', 'true']);
  await h.click('blur-switch');
  await tick();
  assert.deepEqual([h.sync.spotlightBlur, h.node('blur-switch').attributes['aria-checked']], [false, 'false']);
  assert.equal(rescans(h), 2);
  // The rescan a change asks for leaves Settings open.
  h.broadcast({ action: 'scan-started', tabId: 7 });
  h.broadcast({ action: 'findings-updated', tabId: 7, ...state([]) });
  assert.deepEqual([h.node('panel-scan').dataset.state, h.node('scan-prefs').hidden], ['clean', false]);
  h.click('btn-settings');
  assert.equal(h.node('scan-prefs').hidden, true);
});

test('a settings change asks for a scan of the tab it shows, which a restarted worker no longer remembers', async () => {
  const h = await popup({ initial: state([finding]) });
  await h.click('line-120');
  await tick();
  assert.deepEqual(h.messages.filter((m) => m.action === 'disabled-rules-changed').map((m) => m.tabId), [7]);
});

test('a settings change rescans the tab it was made on, even if another tab comes forward while it saves', async () => {
  const h = await popup({ initial: state([finding]) });
  h.click('line-120');
  await h.activate({ id: 8, url: 'https://other.example/', status: 'complete' });
  for (let n = 0; n < 6; n += 1) await tick();
  assert.deepEqual(h.messages.filter((m) => m.action === 'disabled-rules-changed').map((m) => m.tabId), [7]);
});

test('two quick Turn on presses both count: neither save undoes the other', async () => {
  const h = await popup({ initial: state([finding]), rules: RULES, sync: { disabledRules: ['gradient-text', 'gone-rule'] } });
  const [first, second] = h.node('rules-off-list').children.map((row) => row.children[1]);
  first.listeners.click();
  second.listeners.click();
  for (let n = 0; n < 6; n += 1) await tick();
  assert.deepEqual(h.sync.disabledRules, []);
});

test('Longest line is one tab stop, and the arrow keys move between 80 and 120', async () => {
  const h = await popup({ initial: state([finding]) });
  assert.deepEqual([h.node('line-80').attributes.tabindex, h.node('line-120').attributes.tabindex], ['0', '-1']);
  await h.node('line-80').listeners.keydown({ key: 'ArrowRight', preventDefault() {} });
  await tick();
  assert.equal(h.sync.lineLengthMode, 'lax');
  assert.deepEqual([h.node('line-80').attributes.tabindex, h.node('line-120').attributes.tabindex, h.document.activeElement === h.node('line-120')], ['-1', '0', true]);
  await h.node('line-120').listeners.keydown({ key: 'ArrowLeft', preventDefault() {} });
  await tick();
  assert.equal(h.sync.lineLengthMode, 'strict');
});

test('Settings lists the rules turned off by name, and Turn on brings one back', async () => {
  const h = await popup({ initial: state([finding]), rules: RULES, sync: { disabledRules: ['gradient-text', 'gone-rule'] } });
  h.click('btn-settings');
  assert.equal(h.node('rules-off').hidden, false);
  const rows = () => h.node('rules-off-list').children;
  assert.deepEqual(rows().map((row) => row.children[0].textContent), ['Gradient text', 'gone-rule']);
  await rows()[0].children[1].listeners.click();
  await tick();
  assert.deepEqual(h.sync.disabledRules, ['gone-rule']);
  assert.deepEqual(rows().map((row) => row.children[0].textContent), ['gone-rule']);
  assert.equal(rescans(h), 1);
  await rows()[0].children[1].listeners.click();
  await tick();
  assert.equal(h.node('rules-off').hidden, true, 'nothing turned off: no list');
});

// The launch gate: while production doesn't offer sign-in, the store build shows nothing of sign-in or Pro, in the side
// panel or the popup (REN-2932: the account is in the build, held back by the server's word alone).
const PRO = /\bPro\b|sign.?in/i;
test('the store build’s side panel shows no sign-in and no Pro while production offers no sign-in', async () => {
  const store = stagedStore();
  const h = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: false }, root: store });
  assert.equal(h.body.dataset.screen, 'terminal');
  assert.deepEqual(h.acts(), ['settings'], 'the detector and the cog alone');
  assert.doesNotMatch(words(h.body), PRO);
  assert.doesNotMatch(words(h.body), /npx|terminal/i, 'the detector alone: no command to copy');
  const page = readFileSync(path.join(store, 'walks/panel/panel.html'), 'utf8').replace(/<!--[\s\S]*?-->/g, '');
  assert.doesNotMatch(page.replace(/<[^>]+>/g, ' '), PRO);
  assert.doesNotMatch(readFileSync(path.join(store, 'popup/popup.js'), 'utf8') + readFileSync(path.join(store, 'shared/findings-list.js'), 'utf8'), /['"`][^'"`]*\b(Pro|Sign in)\b[^'"`]*['"`]/);
});

// The Options page (right-click the toolbar icon) is in the store build too: it offers no sign-in until the server does.
async function storeOptionsPage(sources, status) {
  const els = {};
  const el = (id) => (els[id] ??= { id, hidden: false, textContent: '', value: '', listeners: {}, addEventListener(type, fn) { this.listeners[type] = fn; }, replaceChildren() {}, setAttribute() {} });
  const context = {
    document: { getElementById: el, body: { dataset: {} }, createElement: () => el(Math.random().toString()) },
    chrome: {
      runtime: { lastError: null, sendMessage: (msg, done) => done(msg.account === 'status' ? status : null) },
      storage: { local: { get: async () => ({}), set: async () => {} }, onChanged: { addListener() {} } },
    },
    URL,
  };
  context.globalThis = context;
  vm.createContext(context);
  for (const source of sources) vm.runInContext(source, context);
  await new Promise((resolve) => setTimeout(resolve, 0));
  return el;
}

test('the store build’s Options page shows no account while production offers no sign-in, and Sign in with Pro once it does', async () => {
  const store = stagedStore();
  const sources = ['popup/words.js', 'popup/settings.js'].map((file) => readFileSync(path.join(store, file), 'utf8'));
  const off = await storeOptionsPage(sources, { ok: true, available: false });
  assert.deepEqual([off('account-label').hidden, off('btn-account').hidden], [true, true]);
  const on = await storeOptionsPage(sources, { ok: true, available: true });
  assert.deepEqual([on('account-label').hidden, on('btn-account').hidden, on('btn-account').textContent], [false, false, 'Sign in with Pro']);
  // The rows set a `display` of their own, which would show the Server field and an empty list of sites regardless.
  assert.match(readFileSync(path.join(store, 'popup/settings.html'), 'utf8'), /\[hidden\] \{ display: none !important; \}/);
});

// Once production offers sign-in, the store build has the signed-out home: every tool, and Journeys with its sign-in.
test('the store build’s side panel opens the signed-out home once production offers sign-in', async () => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: true, signedIn: false }, root: stagedStore() });
  assert.equal(h.body.dataset.screen, 'signed-out');
  assert.deepEqual(h.acts().filter((act) => /^out-|^sign-in$/.test(act)).sort(), ['out-align', 'out-heat', 'out-notan', 'out-slop', 'out-squint', 'sign-in']);
  assert.match(words(h.body), /Before you ship.*Sign in with Pro/s);
});

test('the Firefox popup shows no sign-in and no Pro', async () => {
  const dir = mkdtempSync(path.join(tmpdir(), 'impeccable-firefox-'));
  stages.push(dir);
  stageFirefox(SOURCE, path.join(dir, 'extension'));
  const root = path.join(dir, 'extension');
  const h = await popup({ root, initial: state([finding, slop]), rules: RULES });
  const html = readFileSync(path.join(root, 'popup/popup.html'), 'utf8').replace(/<!--[\s\S]*?-->/g, '');
  assert.doesNotMatch(html.replace(/<[^>]+>/g, ' '), PRO);
  assert.doesNotMatch([...h.nodes.values()].map(words).join(' '), PRO);
});

// Where the build signs in: the home of tools, "Before you ship", with Journeys' dark foot the panel's own sign-in.
test('signed out, the side panel shows the page it is on, the home of tools, and Journeys with Sign in with Pro', async () => {
  const h = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: true, signedIn: false }, signIn: { ok: false } });
  assert.equal(h.body.dataset.screen, 'signed-out');
  assert.equal(where(h), 'tidy.example');
  assert.match(words(h.app), /Before you ship/);
  assert.match(words(h.app.querySelector('[data-act="sign-in"]')), /Journeys[\s\S]*Sign in with Pro/);
  await h.press('sign-in');
  assert.ok(h.sent.some((m) => m.account === 'sign-in'));
});

// Abdul's copy (8 Dec): a failed sign-in in a copy no server lets in says so, not "try again"; any other failure says try again.
test('a failed sign-in says when it is this copy of the extension, and try again otherwise', async () => {
  for (const [why, line] of [['copy', /This copy of Impeccable can’t sign in\. Install Impeccable from the Chrome Web Store\./], ['cancelled', /Sign-in didn’t finish\. Try again\./]]) {
    const h = await sidePanel({ view: STUBS['signed-out'], status: { ok: true, available: true, signedIn: false }, signIn: { ok: false, why } });
    await h.press('sign-in');
    assert.match(words(h.app), line, why);
  }
});

// Catches Scan alone for good after a reload: the panel's first status came before a cold server answered, and the
// panel took "not heard" as "no sign-in" and never asked again.
// Greptile on #1961: a newer version found on a later look, or gone again, changed nothing on the home screen, and a
// line left behind opened nothing. The line comes and goes with the worker's word, and opens the link it was drawn with.
test('the side panel shows a newer version when a later look finds one, takes it away when it goes, and opens its own link', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  const status = { ...signedIn, pro: true };
  const h = await sidePanel({ view: STUBS.idle, status, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  const look = async () => { t.mock.timers.tick(2500); await h.focus(); for (let n = 0; n < 5; n += 1) await tick(); };
  const line = () => h.app.querySelector('[data-update]');
  assert.equal(line(), null);
  status.update = { version: '1.5.0.2', link: 'https://app.impeccable.style/app/-/account?tab=plan#extension' };
  await look();
  assert.ok(line(), 'shown once a look finds it');
  const link = line().children.find((child) => child?.tagName === 'A');
  delete status.update;
  await look();
  assert.equal(line(), null, 'gone once the worker no longer says it');
  for (const click of link.listeners.click) click({ preventDefault() {} });
  assert.equal(h.opened.at(-1).url, 'https://app.impeccable.style/app/-/account?tab=plan#extension', 'a line drawn before opens its own link');
});

// Greptile on #1961: a newer version found while the person writes in Make a persona redrew the screen and took the
// description box from under them. Nothing is redrawn for it while a text field has focus.
test('the side panel keeps the person’s typing when a newer version is found while they write', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  const status = { ...signedIn, pro: true };
  const h = await sidePanel({ view: STUBS.idle, status, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  await h.press('make-persona');
  const box = h.app.querySelector('textarea');
  box.focus();
  status.update = { version: '1.5.0.2', link: 'https://app.impeccable.style/app/-/account?tab=plan#extension' };
  t.mock.timers.tick(2500);
  await h.focus();
  for (let n = 0; n < 5; n += 1) await tick();
  assert.equal(h.app.querySelector('textarea'), box, 'the same box, still theirs');
});

// Greptile on #1961: a newer version found while the person typed in the home's task box was kept but never drawn,
// since later answers saw no change. It's drawn on the next answer that comes while they aren't typing.
test('the side panel draws a newer version found while the person typed, once they stop', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'] });
  const status = { ...signedIn, pro: true };
  const h = await sidePanel({ view: STUBS.idle, status, personas: [{ name: 'Mira', role: '', slug: 'mira' }] });
  const look = async () => { t.mock.timers.tick(2500); await h.focus(); for (let n = 0; n < 5; n += 1) await tick(); };
  const box = h.app.querySelector('textarea');
  box.focus();
  status.update = { version: '1.5.0.2', link: 'https://app.impeccable.style/app/-/account?tab=plan#extension' };
  await look();
  assert.equal(h.app.querySelector('[data-update]'), null, 'held back while they type');
  // They stop typing: focus goes to a button.
  h.app.querySelector('[data-act="settings"]').focus();
  await look();
  assert.ok(h.app.querySelector('[data-update]'), 'drawn once they stop');
});

test('the side panel shows Scan while sign-in is not known, asks again by itself, and then offers Sign in with Pro', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const status = { ok: true, available: false, undecided: true };
  const h = await sidePanel({ view: STUBS['signed-out'], status });
  const wait = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 5; n += 1) await tick(); };
  assert.equal(h.body.dataset.screen, 'terminal');
  assert.equal(h.acts().includes('sign-in'), false, 'no sign-in without the server’s yes');
  await wait(2000);
  assert.equal(h.body.dataset.screen, 'terminal', 'still not heard: Scan alone');
  Object.assign(status, { available: true, signedIn: false, undecided: false });
  await wait(4000);
  assert.equal(h.body.dataset.screen, 'signed-out', 'asked again with no focus, and the server said yes');
  assert.ok(h.acts().includes('sign-in'));
  Object.assign(status, { available: false, undecided: true });
  await h.focus();
  assert.equal(h.body.dataset.screen, 'signed-out', 'an answer that decides nothing keeps the offer');
  Object.assign(status, { undecided: false });
  await wait(2000);
  assert.equal(h.body.dataset.screen, 'terminal', 'asked again, and the server saying no is Scan alone');
});

for (const [label, status] of [['no account', { ok: true, available: false }], ['no Pro', { ok: true, available: true, signedIn: true, pro: false }]]) {
  test(`with ${label}, the side panel names the page it is on above Scan`, async () => {
    const h = await sidePanel({ view: STUBS['signed-out'], status });
    assert.equal(where(h), 'tidy.example');
    await h.navigate('https://other.example/a');
    assert.equal(where(h), 'other.example');
  });
}

// The Options page of a build loaded unpacked, with the worker's answers stubbed: `answer(msg)` answers each message,
// and every message is kept in order.
async function optionsPage(answer, { sites = [] } = {}) {
  const els = {};
  const el = (id) => (els[id] ??= { id, hidden: false, textContent: '', value: '', listeners: {}, children: [], addEventListener(type, fn) { this.listeners[type] = fn; }, replaceChildren(...kids) { this.children = kids; }, append(...kids) { this.children.push(...kids); }, setAttribute() {} });
  const written = [];
  const sent = [];
  const context = {
    document: { getElementById: el, body: { dataset: {} }, createElement: () => el(Math.random().toString()) },
    chrome: {
      runtime: { lastError: null, sendMessage: (msg, done) => { sent.push(msg); Promise.resolve(answer(msg)).then(done); } },
      storage: { local: { get: async () => ({ agentSites: sites }), set: async (values) => { written.push(values); } }, onChanged: { addListener() {} } },
    },
    URL,
  };
  context.globalThis = context;
  vm.createContext(context);
  for (const file of ['popup/words.js', 'popup/settings.js']) vm.runInContext(readFileSync(path.join(SOURCE, file), 'utf8'), context);
  await new Promise((resolve) => setTimeout(resolve, 0));
  return { el, sent, written };
}
const PRODUCTION_STATUS = { ok: true, available: true, signedIn: false, server: 'https://api.impeccable.style', unpacked: true };

// The store reviewer's way in: a small link in Options, only while signed out and the server says its reviewer sign-in
// is open, asking for the reviewer's sign-in. Outside a review window, signed-out people see nothing new.
test('Options offers the store reviewer’s sign-in only during a review window, and asks the worker for it', async () => {
  const REVIEW = { ...PRODUCTION_STATUS, reviewer: true };
  const page = await optionsPage((msg) => (msg.account === 'sign-in' ? { ok: false, why: 'cancelled' } : REVIEW));
  assert.deepEqual([page.el('btn-reviewer').hidden, page.el('btn-reviewer').textContent], [false, 'Chrome Web Store reviewer? Sign in here']);
  await page.el('btn-reviewer').listeners.click();
  assert.deepEqual(JSON.parse(JSON.stringify(page.sent.filter((m) => m.account === 'sign-in'))), [{ account: 'sign-in', reviewer: true }]);
  const normal = await optionsPage(() => PRODUCTION_STATUS);
  const signedIn = await optionsPage(() => ({ ...REVIEW, signedIn: true, email: 'r@example.com' }));
  const off = await optionsPage(() => ({ ok: true, available: false, reviewer: true }));
  assert.deepEqual([normal.el('btn-reviewer').hidden, signedIn.el('btn-reviewer').hidden, off.el('btn-reviewer').hidden], [true, true, true]);
});

// Signed in, yet the account didn't load (the server refused it a moment after the sign-in, as when a switch is still
// reaching every server): Options says so, rather than showing a sign-in with no account.
test('Options says the account didn’t load when a sign-in finishes but the account is refused', async () => {
  const REVIEW = { ...PRODUCTION_STATUS, reviewer: true };
  for (const button of ['btn-account', 'btn-reviewer']) {
    const page = await optionsPage((msg) => (msg.account === 'sign-in' ? { ...REVIEW, signedIn: true } : REVIEW));
    await page.el(button).listeners.click();
    assert.equal(page.el('account-error').textContent, 'Signed in, but your account didn’t load. Try again in a minute.', button);
  }
  const fine = await optionsPage((msg) => (msg.account === 'sign-in' ? { ...REVIEW, signedIn: true, email: 'r@example.com' } : REVIEW));
  await fine.el('btn-reviewer').listeners.click();
  assert.equal(fine.el('account-error').textContent, '');
});

// Greptile on #1932: Options' Remove wrote the list from its own page, and could undo an Always allow saved meanwhile,
// or be undone by one. It asks the worker, the list's one writer, and writes nothing itself.
test('Options removes a site your agent may always use through the worker, never by writing the list itself', async () => {
  const page = await optionsPage(() => PRODUCTION_STATUS, { sites: ['https://linear.app', 'https://figma.com'] });
  const rows = page.el('agent-sites-list').children;
  assert.equal(rows.length, 2);
  const remove = rows[1].children[1];
  await remove.listeners.click();
  assert.deepEqual(JSON.parse(JSON.stringify(page.sent.filter((m) => m.account === 'forget-site'))), [{ account: 'forget-site', origin: 'https://figma.com' }]);
  assert.equal(page.written.length, 0);
});

// Paul's report (7 Dec): typing staging into Server and pressing Sign in signed in to production.
test('Options signs in to the server typed in its field, even when Sign in is pressed before the field commits', async () => {
  let server = PRODUCTION_STATUS.server;
  const page = await optionsPage(async (msg) => {
    if (msg.account === 'server') { await new Promise((r) => setTimeout(r, 20)); server = msg.server; }
    return { ...PRODUCTION_STATUS, server, ...(msg.account === 'sign-in' ? { signedIn: true, signedInTo: server } : {}) };
  });
  page.el('account-server').value = 'https://api.impeccable-staging.style/';
  await page.el('btn-account').listeners.click();
  assert.deepEqual(page.sent.map((m) => m.account), ['status', 'server', 'sign-in']);
  assert.equal(page.sent[1].server, 'https://api.impeccable-staging.style');
  assert.equal(page.el('account-server').value, 'https://api.impeccable-staging.style');
});

test('Options says so when the worker refuses a server, shows the one it keeps, and signs in to nothing', async () => {
  const page = await optionsPage((msg) => (msg.account === 'server' ? { ok: false, why: 'server' } : PRODUCTION_STATUS));
  page.el('account-server').value = 'https://evil.example';
  await page.el('account-server').listeners.change({ target: page.el('account-server') });
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.match(page.el('account-error').textContent, /isn’t an Impeccable server/);
  assert.equal(page.el('account-server').value, PRODUCTION_STATUS.server);
  page.el('account-server').value = 'https://evil.example';
  await page.el('btn-account').listeners.click();
  assert.equal(page.sent.some((m) => m.account === 'sign-in'), false);
});

test('Options keeps a sign-in the typed server already has: Sign in never signs out', async () => {
  let server = PRODUCTION_STATUS.server;
  const page = await optionsPage((msg) => {
    if (msg.account === 'server') server = msg.server;
    // Staging already holds a sign-in from an earlier visit.
    return { ...PRODUCTION_STATUS, server, signedIn: server !== PRODUCTION_STATUS.server, email: 'paul@example.test' };
  });
  page.el('account-server').value = 'https://api.impeccable-staging.style';
  await page.el('btn-account').listeners.click();
  assert.deepEqual(page.sent.map((m) => m.account), ['status', 'server']);
});

test('Options signs in to the server the field ends on when it changes twice before Sign in', async () => {
  let server = PRODUCTION_STATUS.server;
  const page = await optionsPage(async (msg) => {
    if (msg.account === 'server') { await new Promise((r) => setTimeout(r, msg.server.includes('staging') ? 30 : 5)); server = msg.server; }
    return { ...PRODUCTION_STATUS, server };
  });
  void page.el('account-server').listeners.change({ target: { value: 'https://api.impeccable-staging.style' } });
  page.el('account-server').value = PRODUCTION_STATUS.server;
  await page.el('btn-account').listeners.click();
  assert.deepEqual(page.sent.map((m) => [m.account, m.server]), [['status', undefined], ['server', 'https://api.impeccable-staging.style'], ['server', PRODUCTION_STATUS.server], ['sign-in', undefined]]);
  assert.equal(server, PRODUCTION_STATUS.server);
});

/* ------------------------------ Slop check scans by itself ------------------------------ */

const NOTHING = { findings: [], url: '', scanComplete: false, scanning: false, scanError: null };
const FOUND = [{ selector: '.a', findings: [{ type: 'x', name: 'X', category: 'quality', detail: 'd' }] }];
const NEXT = 'https://example.test/next';
/** The detector with Slop check open on it (`open`), on a clock the test moves with `wait`. */
async function slopCheck(t, { initial = NOTHING, open = true, search = '' } = {}) {
  t.mock.timers.reset();
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 1_000_000 });
  const h = await popup({ initial, search });
  const box = h.node('panel-scan');
  h.state = () => box.dataset.state;
  h.scans = () => h.messages.filter((m) => m.action === 'scan').length;
  h.wait = async (ms) => { t.mock.timers.tick(ms); for (let n = 0; n < 3; n += 1) await tick(); };
  h.open = async (yes) => { if (yes) box.dataset.auto = 'yes'; else delete box.dataset.auto; box.listeners.auto(); for (let n = 0; n < 3; n += 1) await tick(); };
  h.to = (change) => { Object.assign(h.tab, change); h.navigate(change); };
  h.say = (action, more) => h.broadcast({ action, tabId: h.tab.id, ...more });
  h.finish = () => { h.say('scan-started'); h.say('findings-updated', { findings: FOUND, url: h.tab.url, scanComplete: true }); };
  if (open) await h.open(true);
  return h;
}

test('Slop check scans the page it opens on once, never showing Scan this page', async (t) => {
  const h = await slopCheck(t);
  assert.deepEqual([h.scans(), h.state()], [1, 'scanning']);
  h.finish();
  assert.deepEqual([h.state(), h.node('scan-label').textContent, h.node('copy-label').textContent], ['found', 'Rescan', 'Copy all issues']);
});

test('opened from the home, Slop check’s opening and its press of Scan are one scan', async (t) => {
  const h = await slopCheck(t, { open: false });
  const opening = h.open(true);
  void h.click('btn-scan');
  await opening;
  await h.wait(20);
  assert.equal(h.scans(), 1);
});

for (const first of ['navigated', 'complete']) {
  test(`Slop check scans the next page once, after it loads (${first} first), and drops the last page’s late results`, async (t) => {
    const h = await slopCheck(t);
    h.finish();
    h.to({ status: 'loading', url: NEXT });
    await h.wait(800);
    assert.deepEqual([h.state(), h.scans()], ['scanning', 1]);
    h.say('findings-updated', { findings: FOUND, url: pageUrl, scanComplete: true });
    assert.equal(h.state(), 'scanning');
    if (first === 'navigated') { h.say('navigated'); h.to({ status: 'complete' }); } else { h.to({ status: 'complete' }); h.say('navigated'); }
    await h.wait(0);
    h.finish();
    await h.wait(800);
    assert.deepEqual([h.state(), h.scans()], ['found', 2]);
  });
}

test('a page that changes its own address is scanned once it has settled, or by its own rescan after Back', async (t) => {
  for (const rescans of [false, true]) {
    const h = await slopCheck(t);
    h.finish();
    h.to({ status: 'loading', url: NEXT });
    h.to({ status: 'complete' });
    await h.wait(500);
    assert.deepEqual([h.state(), h.scans()], ['scanning', 1]);
    if (rescans) h.finish();
    await h.wait(400);
    assert.deepEqual([h.state(), h.scans()], rescans ? ['found', 1] : ['scanning', 2]);
  }
});

test('Slop check scans a reloaded page again, and keeps its results as the #fragment moves', async (t) => {
  const h = await slopCheck(t);
  h.finish();
  h.to({ status: 'loading', url: 'https://example.test/page#other' });
  h.to({ status: 'complete' });
  await h.wait(800);
  assert.deepEqual([h.state(), h.scans()], ['found', 1]);
  h.to({ status: 'loading' });
  await h.wait(750);
  h.say('navigated');
  h.to({ status: 'complete' });
  await h.wait(0);
  assert.equal(h.scans(), 2);
});

test('an app’s own route in the #fragment is another page: Slop check scans it', async (t) => {
  const h = await slopCheck(t);
  h.finish();
  for (const [route, scans] of [['#/products', 2], ['#/checkout', 3], ['#!help', 4]]) {
    h.to({ status: 'loading', url: `https://example.test/page${route}` });
    h.to({ status: 'complete' });
    await h.wait(800);
    assert.deepEqual([route, h.scans()], [route, scans]);
    h.say('scan-started');
    h.say('findings-updated', { findings: FOUND, url: `https://example.test/page${route}`, scanComplete: true });
  }
});

test('a scan that failed in Slop check is tried again only when asked', async (t) => {
  const h = await slopCheck(t);
  h.say('scan-started');
  h.say('scan-failed', { message: 'no' });
  h.to({ status: 'complete' });
  await h.wait(800);
  assert.deepEqual([h.state(), h.scans(), h.node('scan-label').textContent], ['failed', 1, 'Rescan']);
  await h.click('btn-scan');
  assert.deepEqual([h.state(), h.scans()], ['scanning', 2]);
});

test('Slop check scans only a tab that has no results, no scan under way, none that failed, and can be read', async (t) => {
  const tabs = {
    1: ['https://one.example/', { ...NOTHING, findings: FOUND, url: 'https://one.example/', scanComplete: true }, 'found', 0],
    2: ['https://two.example/', { ...NOTHING, scanning: true }, 'scanning', 0],
    3: ['https://three.example/', { ...NOTHING, scanError: 'no' }, 'failed', 0],
    4: ['chrome://extensions/', NOTHING, 'blocked', 0],
    5: ['https://five.example/', NOTHING, 'scanning', 1],
  };
  const h = await slopCheck(t, { initial: (id) => tabs[id]?.[1] ?? NOTHING });
  h.finish();
  for (const [id, [url, , state, scans]] of Object.entries(tabs)) {
    const switched = h.activate({ id: Number(id), url, status: 'complete' });
    assert.notEqual(h.state(), 'rest');
    await switched;
    await h.wait(0);
    assert.deepEqual([id, h.state(), h.scans() - 1], [id, state, scans]);
  }
});

// The side panel is its tab's alone (walks/toolbar.js): another in front hides it, and it neither scans nor outlines that one.
test('with another tab in front, Slop check’s outlines go and nothing is scanned; back on its tab, they and its findings are there', async (t) => {
  let worker = NOTHING;
  const h = await slopCheck(t, { search: '?tab=7', initial: () => worker });
  h.finish();
  worker = { ...NOTHING, findings: FOUND, url: pageUrl, scanComplete: true };
  const own = h.tab;
  const outlines = () => h.messages.filter((m) => m.action === 'outlines').map((m) => [m.tabId, m.visible]);
  assert.deepEqual([h.scans(), outlines()], [1, [[7, true]]]);
  await h.activateElsewhere();
  assert.deepEqual([outlines().length, h.state()], [1, 'found'], 'a switch in another window is nothing to it');
  for (const other of [{ id: 8, url: NEXT, status: 'complete' }, { id: 9, url: 'chrome://settings/', status: 'complete' }]) {
    await h.activate(other);
    h.to({ status: 'loading', url: `${other.url}?again` });
    h.to({ status: 'complete' });
    await h.wait(3000);
    assert.notEqual(h.state(), 'blocked');
  }
  assert.deepEqual([h.scans(), outlines().slice(1)], [1, [[7, false], [7, false]]]);
  await h.activate(own);
  await h.wait(0);
  assert.deepEqual([h.scans(), outlines().at(-1), h.state()], [1, [7, true], 'found']);
  h.say('overlays-toggled-broadcast', { visible: false });
  const said = outlines().length;
  await h.activate({ id: 8, url: NEXT, status: 'complete' });
  await h.activate(own);
  assert.equal(outlines().length, said, 'hidden by hand, they stay hidden');
});

test('a page left before Slop check could scan it is scanned when its tab is back in front', async (t) => {
  const h = await slopCheck(t, { search: '?tab=7' });
  h.finish();
  const own = h.tab;
  h.to({ status: 'loading', url: NEXT });
  await h.activate({ id: 8, url: 'https://other.example/', status: 'complete' });
  await h.wait(3000);
  assert.equal(h.scans(), 1);
  await h.activate({ ...own, url: NEXT, status: 'complete' });
  await h.wait(900);
  assert.deepEqual([h.scans(), h.messages.filter((m) => m.action === 'scan').at(-1).tabId], [2, 7]);
});

test('Slop check left while a page loads or settles scans nothing, and a page is never scanned by itself outside it', async (t) => {
  for (const loading of [true, false]) {
    const h = await slopCheck(t);
    h.finish();
    h.to({ status: 'loading', url: NEXT });
    if (!loading) h.to({ status: 'complete' });
    await h.open(false);
    if (loading) { h.say('navigated'); h.to({ status: 'complete' }); }
    await h.wait(900);
    assert.deepEqual([loading, h.scans(), h.state()], [loading, 1, 'rest']);
  }
  const h = await slopCheck(t, { open: false });
  h.to({ status: 'loading', url: NEXT });
  assert.equal(h.state(), 'loading');
  h.say('navigated');
  await h.wait(800);
  assert.deepEqual([h.scans(), h.state(), h.node('scan-label').textContent], [0, 'rest', 'Scan this page']);
});
