import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import vm from 'node:vm';
import { webcrypto } from 'node:crypto';

import { stageFirefox, stageReviewerTest, stageStore } from '../scripts/lib/extension-manifests.js';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

// Run the real worker with browser API boundaries replaced. Firefox exposes
// getContexts, but rejects OFFSCREEN_DOCUMENT before the scan can start.
function scannerHarness({ firefox = false, existingHost = false, failFirstCreate = false, failScanDelivery = false, deliverScan, recoverScan, inject, ping, measure, answer } = {}) {
  const runtimeMessages = [];
  const tabMessages = [];
  const frames = [];
  const badgeState = new Map();
  const patchBadge = (tabId, patch) => badgeState.set(tabId, { ...(badgeState.get(tabId) ?? {}), ...patch });
  let creates = 0;
  let ready = existingHost;
  const listeners = {};
  const event = name => ({ addListener(callback) { listeners[name] = callback; } });
  const chrome = {
    runtime: {
      id: 'test',
      onMessage: event('message'),
      getURL: (file) => `moz-extension://test/${file}`,
      async getContexts(filter) {
        if (firefox) throw new Error('Invalid enumeration value "OFFSCREEN_DOCUMENT"');
        assert.deepEqual(Array.from(filter.contextTypes), ['OFFSCREEN_DOCUMENT']);
        return ready ? [{}] : [];
      },
      async sendMessage(message) {
        runtimeMessages.push(message);
        if (message.action === 'ping') return ping ? ping() : { ok: ready };
      },
    },
    action: {
      async setBadgeText({ text, tabId }) { patchBadge(tabId, { text }); },
      async setBadgeBackgroundColor({ color, tabId }) { patchBadge(tabId, { color }); },
      async setBadgeTextColor({ color, tabId }) { patchBadge(tabId, { textColor: color }); },
    },
    webNavigation: { onCompleted: event('navigation') },
    scripting: { async executeScript() { if (inject) await inject(); } },
    storage: { sync: { async get(defaults) { return defaults; } } },
    tabs: {
      onRemoved: event('removed'),
      async sendMessage(tabId, message) {
        tabMessages.push({ tabId, ...message });
        if (failScanDelivery && message.action === 'scan') throw new Error('Receiving end does not exist');
        if (deliverScan && message.action === 'scan') return deliverScan(message);
        if (measure && message.action === 'measure') return measure(message);
        if (message.action === 'get-scan-id') return { scanId: recoverScan ? await recoverScan() : null };
        if (answer) return answer(message);
      },
    },
  };
  function create() {
    creates++;
    if (failFirstCreate && creates === 1) throw new Error('host creation failed');
    ready = true;
  }
  const document = firefox ? {
    getElementById: (id) => frames.find(frame => frame.id === id) || null,
    createElement(tag) { assert.equal(tag, 'iframe'); return {}; },
    body: { appendChild(frame) { create(); frames.push(frame); } },
  } : undefined;
  if (!firefox) chrome.offscreen = { async createDocument() { create(); } };
  const context = vm.createContext({ chrome, document, setTimeout, clearTimeout, crypto: webcrypto, URL });
  vm.runInContext(readFileSync(path.join(ROOT, 'extension/background/service-worker.js'), 'utf8'), context);
  return { context, frames, runtimeMessages, tabMessages, listeners, badgeState, creates: () => creates };
}

describe('ask badge priority over scan badges', () => {
  it('overrides per-tab scan badges (counts, empty clean scans, and quiet scans) while asking and restores them afterward', () => {
    const h = scannerHarness({});
    vm.runInContext(`
      getState(7).findings = [{ findings: [{ id: 'a' }, { id: 'b' }, { id: 'c' }] }];
      updateBadge(7);
      getState(8).findings = [];
      updateBadge(8);
      getState(9).quietBadge = true;
    `, h.context);
    assert.deepEqual(h.badgeState.get(7), { text: '3', color: '#ffba00', textColor: '#0b0903' });
    assert.deepEqual(h.badgeState.get(8), { text: '', color: '#ffba00', textColor: '#0b0903' });

    const ask = { text: '!', color: '#f59e0b', textColor: '#0b0903' };
    h.context.impeccableBadges.setAsk(ask);
    assert.deepEqual(h.badgeState.get(7), ask);
    assert.deepEqual(h.badgeState.get(8), ask);
    assert.deepEqual(h.badgeState.get(9), ask);

    // A scan completing mid-ask must not overwrite the waiting question badge.
    vm.runInContext(`
      getState(7).findings = [{ findings: [{ id: 'a' }, { id: 'b' }, { id: 'c' }, { id: 'd' }, { id: 'e' }] }];
      updateBadge(7);
    `, h.context);
    assert.deepEqual(h.badgeState.get(7), ask);

    // Once answered, each scanned tab restores its current scan badge and quiet tabs clear '!'.
    h.context.impeccableBadges.setAsk(null);
    assert.deepEqual(h.badgeState.get(7), { text: '5', color: '#ffba00', textColor: '#0b0903' });
    assert.deepEqual(h.badgeState.get(8), { text: '', color: '#ffba00', textColor: '#0b0903' });
    assert.equal(h.badgeState.get(9).text, '');
  });

  it('does not mark tabs created only by get-state as badged so restart cleanup still clears stale badges', () => {
    const h = scannerHarness({});
    vm.runInContext('getState(10);', h.context);
    assert.equal(h.context.impeccableBadges.hasTab(10), false);
    assert.equal(h.context.impeccableBadges.hasBadgedTab(10), false);

    // setAsk leaves unbadged get-state entries alone so toolbar.js can read and restore pre-restart scan badges.
    const ask = { text: '!', color: '#f59e0b', textColor: '#0b0903' };
    h.context.impeccableBadges.setAsk(ask);
    assert.equal(h.badgeState.has(10), false);
    h.context.impeccableBadges.setAsk(null);

    // Once a real scan updates the badge in this worker, both predicates become true.
    vm.runInContext('updateBadge(10);', h.context);
    assert.equal(h.context.impeccableBadges.hasTab(10), true);
    assert.equal(h.context.impeccableBadges.hasBadgedTab(10), true);
  });
});

describe('extension settings rescans', () => {
  it('scans the tab a settings change names, even when a restarted worker remembers no tabs', async () => {
    const h = scannerHarness({});
    h.listeners.message({ action: 'disabled-rules-changed', tabId: 7 }, {}, () => {});
    for (let n = 0; n < 20 && !h.tabMessages.length; n += 1) await new Promise((resolve) => setImmediate(resolve));
    assert.deepEqual(h.tabMessages.filter((m) => m.action === 'scan').map((m) => m.tabId), [7]);
  });
});

describe('extension rule core startup', () => {
  it('scans in Firefox without calling its unsupported offscreen APIs', async () => {
    const h = scannerHarness({ firefox: true });
    await vm.runInContext('sendScanToTab(7)', h.context);
    assert.equal(h.tabMessages.length, 1, JSON.stringify(h.runtimeMessages));
    assert.equal(h.tabMessages[0].action, 'scan');
    assert.equal(h.frames.length, 1);
    assert.equal(h.frames[0].src, 'moz-extension://test/offscreen/offscreen.html');
    assert.equal(h.frames[0].hidden, true);
  });

  for (const firefox of [false, true]) {
    const browser = firefox ? 'Firefox' : 'Chrome';
    it(`shares one core host across concurrent and repeated ${browser} scans`, async () => {
      const h = scannerHarness({ firefox });
      await vm.runInContext('Promise.all([sendScanToTab(7), sendScanToTab(8)])', h.context);
      await vm.runInContext('sendScanToTab(7)', h.context);
      assert.equal(h.creates(), 1);
      assert.deepEqual(h.tabMessages.map(m => m.tabId), [7, 8, 7]);
    });

    it(`reports ${browser} host failures and retries on the next scan`, async () => {
      const h = scannerHarness({ firefox, failFirstCreate: true });
      await vm.runInContext('sendScanToTab(7)', h.context);
      assert.equal(h.tabMessages.length, 0);
      assert.match(h.runtimeMessages.find(m => m.action === 'scan-failed')?.message || '', /host creation failed/);
      await vm.runInContext('sendScanToTab(7)', h.context);
      assert.equal(h.tabMessages.length, 1);
      assert.equal(h.creates(), 2);
    });

    it(`waits for the ${browser} core to answer before scanning`, async () => {
      let answer;
      const h = scannerHarness({ firefox, ping: () => new Promise(resolve => { answer = resolve; }) });
      const scan = vm.runInContext('sendScanToTab(7)', h.context);
      await new Promise(resolve => setImmediate(resolve));
      assert.equal(h.tabMessages.length, 0);
      answer({ ok: true });
      await scan;
      assert.equal(h.tabMessages.length, 1);
    });

    it(`surfaces ${browser} WASM startup errors instead of reporting a clean page`, async () => {
      const h = scannerHarness({ firefox, ping: () => ({ ok: false, error: 'WASM failed to load' }) });
      await vm.runInContext('sendScanToTab(7)', h.context);
      assert.equal(h.tabMessages.length, 0);
      assert.match(h.runtimeMessages.find(m => m.action === 'scan-failed')?.message || '', /WASM failed to load/);
    });

    it(`retries while the ${browser} core message listener is not registered`, async () => {
      let pings = 0;
      const h = scannerHarness({ firefox, ping: () => {
        assert.equal(h.tabMessages.length, 0, 'scan must wait for a successful ping');
        if (++pings <= 2) throw new Error('Could not establish connection. Receiving end does not exist.');
        return { ok: true };
      } });
      await vm.runInContext('sendScanToTab(7)', h.context);
      assert.equal(pings, 3);
      assert.equal(h.creates(), 1);
      assert.deepEqual(h.tabMessages.map(m => [m.tabId, m.action]), [[7, 'scan']]);
      assert.equal(h.runtimeMessages.filter(m => m.action === 'scan-failed').length, 0);
    });

    it(`reports exhausted ${browser} startup retries and recovers on the next scan`, async () => {
      let listenerReady = false;
      let pings = 0;
      const h = scannerHarness({ firefox, ping: () => {
        pings++;
        if (!listenerReady) throw new Error('Could not establish connection. Receiving end does not exist.');
        return { ok: true };
      } });
      await vm.runInContext('sendScanToTab(7)', h.context);
      assert.equal(pings, 50);
      assert.equal(h.tabMessages.length, 0);
      const failures = h.runtimeMessages.filter(m => m.action === 'scan-failed');
      assert.equal(failures.length, 1);
      assert.equal(failures[0].tabId, 7);
      assert.match(failures[0].message, /rule core did not answer/);

      listenerReady = true;
      await vm.runInContext('sendScanToTab(7)', h.context);
      assert.equal(pings, 51, 'a failed startup must not leave a cached rejected promise');
      assert.equal(h.creates(), 1, 'reuse the existing core host');
      assert.deepEqual(h.tabMessages.map(m => [m.tabId, m.action]), [[7, 'scan']]);
      assert.equal(h.runtimeMessages.filter(m => m.action === 'scan-failed').length, 1);
      if (firefox) assert.equal(h.frames.length, 1, 'reuse the existing background iframe');
    });
  }

  it('reuses an existing Chrome offscreen document after worker restart', async () => {
    const h = scannerHarness({ existingHost: true });
    await vm.runInContext('sendScanToTab(7)', h.context);
    assert.equal(h.creates(), 0);
    assert.equal(h.tabMessages.length, 1);
  });
});

// The DevTools pane is retired (REN-2575): the detector is the side panel in Chrome and the popup in Firefox.
describe('extension packaging', () => {
  it('ships no DevTools page in the Chrome, store or Firefox build', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'impeccable-builds-'));
    try {
      const source = path.join(ROOT, 'extension');
      const builds = {
        chrome: [JSON.parse(readFileSync(path.join(source, 'manifest.json'), 'utf8')), source],
        store: [stageStore(source, path.join(dir, 'store')), path.join(dir, 'store')],
        firefox: [stageFirefox(source, path.join(dir, 'firefox')), path.join(dir, 'firefox')],
      };
      for (const [name, [manifest, folder]] of Object.entries(builds)) {
        assert.equal('devtools_page' in manifest, false, name);
        assert.equal(existsSync(path.join(folder, 'devtools')), false, name);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('The reviewer-test build', () => {
  // The store build loaded unpacked gets a random ID, which sign-in refuses. The reviewer-test build is the same store
  // build with the source's public key, so it loads as the one unpacked ID sign-in knows; the store build keeps none.
  it('keeps the public key in the reviewer-test build and none in the store build, which are otherwise the same', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'impeccable-reviewer-test-'));
    try {
      const source = path.join(ROOT, 'extension');
      const { key } = JSON.parse(readFileSync(path.join(source, 'manifest.json'), 'utf8'));
      const store = stageStore(source, path.join(dir, 'store'));
      const test = stageReviewerTest(source, path.join(dir, 'test'));
      const written = (name) => JSON.parse(readFileSync(path.join(dir, name, 'manifest.json'), 'utf8'));
      assert.ok(key, 'the source manifest has the key');
      assert.equal('key' in written('store'), false, 'the store build has no key');
      assert.equal(written('test').key, key, 'the reviewer-test build has the source key');
      const { key: _key, ...rest } = test;
      assert.deepEqual(rest, store);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe('Live in the builds', () => {
  // REN-2932: the store build carries the account and Live, held to production; Firefox stays the detector alone.
  it('puts the account and Live in the store build, held to production, and leaves them out of Firefox', () => {
    const dir = mkdtempSync(path.join(tmpdir(), 'impeccable-live-builds-'));
    try {
      const source = path.join(ROOT, 'extension');
      const store = stageStore(source, path.join(dir, 'store'));
      stageFirefox(source, path.join(dir, 'firefox'));
      for (const file of ['worker', 'pill', 'capture', 'render', 'fence']) {
        assert.equal(existsSync(path.join(dir, 'store', `account/live/${file}.js`)), true, `store ships ${file}.js`);
        assert.equal(existsSync(path.join(dir, 'firefox', `account/live/${file}.js`)), false, `firefox ships ${file}.js`);
      }
      assert.match(readFileSync(path.join(dir, 'store/background/chrome-worker.js'), 'utf8'), /^import '\.\.\/account\/worker\.js';/m);
      assert.match(readFileSync(path.join(dir, 'store/shared/build.js'), 'utf8'), /account: true, devHosts: false, agent: true/, 'production alone, the agent’s line included');
      for (const permission of ['identity', 'alarms', 'nativeMessaging']) assert.ok(store.permissions.includes(permission), permission);
      assert.equal(store.permissions.includes('notifications'), false, 'no Chrome notifications');
      assert.equal('key' in store, false, 'the store gives the id');
      // Content scripts on production hosts only; Live's fence on loopback alone, where Live runs.
      const fence = store.content_scripts.find((entry) => entry.js.includes('account/live/fence.js'));
      assert.ok(fence?.matches.includes('http://localhost/*'));
      for (const entry of store.content_scripts.filter((e) => e !== fence)) {
        for (const match of entry.matches) assert.match(match, /^https:\/\/(impeccable\.reviews|app\.impeccable\.style)\//, `${entry.js}: ${match}`);
      }
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  // REN-2931: the fence is the page's first window listener only if Chrome loads it at document_start, in the top frame,
  // on every loopback host Live runs on (the fence test in extension-live loads it by hand, so it can't see this).
  it('loads the preview fence first on loopback apps, top frame only', () => {
    const manifest = JSON.parse(readFileSync(path.join(ROOT, 'extension/manifest.json'), 'utf8'));
    const entry = manifest.content_scripts.find((s) => s.js.includes('account/live/fence.js'));
    assert.deepEqual([entry?.run_at, entry?.all_frames ?? false, entry?.js], ['document_start', false, ['account/live/fence.js']]);
    for (const host of ['localhost', '*.localhost', '127.0.0.1', '[::1]']) {
      for (const scheme of ['http', 'https']) assert.ok(entry.matches.includes(`${scheme}://${host}/*`), `${scheme}://${host}`);
    }
  });
});

describe('extension badge colors', () => {
  // Optional-call syntax on a method a browser does not implement returns
  // undefined, and .catch on undefined throws: updateBadge would abort before
  // it set the badge at all. Firefox's action API has no setBadgeTextColor,
  // so the call has to be guarded by an existence check, not by `?.`.
  it('guards setBadgeTextColor instead of chaining .catch onto an optional call', () => {
    const source = readFileSync(path.join(ROOT, 'extension/background/service-worker.js'), 'utf-8');

    assert.doesNotMatch(
      source,
      /setBadgeTextColor\?\.\([^)]*\)\s*\.catch/s,
      'setBadgeTextColor?.(...).catch(...) throws wherever the method is missing',
    );
    assert.match(
      source,
      /typeof chrome\.action\.setBadgeTextColor === 'function'/,
      'the call needs an existence check around it',
    );
    assert.match(
      source,
      /typeof pending\.catch === 'function'/,
      'the return value needs a promise check before .catch',
    );
  });

  it('paints the badge in kinpaku gold with ink text', () => {
    const source = readFileSync(path.join(ROOT, 'extension/background/service-worker.js'), 'utf-8');

    assert.match(source, /setBadgeBackgroundColor\(\{ color: '#ffba00'/);
    assert.match(source, /setBadgeTextColor\(\{ color: '#0b0903'/);
    assert.doesNotMatch(source, /#d6336c/, 'the magenta badge is retired');
  });
});


describe('extension popup scan state', () => {
  const url = 'https://example.test/scanned#card';
  function report(h, findings = [], scanComplete = true) {
    const scanId = vm.runInContext("getState(7).scanId ||= 'test-scan'", h.context);
    h.listeners.message({ action: 'findings', findings, scanComplete, scanId }, { url, tab: { id: 7 } }, () => {});
  }
  function state(h) {
    let result;
    h.listeners.message({ action: 'get-state', tabId: 7 }, {}, value => { result = value; });
    return result;
  }

  it('keeps partial scan reports incomplete until the final result', () => {
    const h = scannerHarness();
    report(h, [], false);
    assert.equal(state(h).scanComplete, false);
    assert.equal(h.runtimeMessages.at(-1).scanComplete, false);
    report(h);
    assert.equal(state(h).scanComplete, true);
    assert.equal(h.runtimeMessages.at(-1).scanComplete, true);
  });

  it('marks an empty scan complete and includes the source URL in popup broadcasts', () => {
    const h = scannerHarness();
    assert.equal(state(h).scanComplete, false);
    report(h);
    assert.equal(state(h).scanComplete, true);
    assert.equal(state(h).url, url);
    const message = h.runtimeMessages.find(message => message.action === 'findings-updated');
    assert.equal(message.url, url);
    assert.equal(message.tabId, 7);
    assert.equal(message.findings.length, 0);
  });

  it('tracks live SPA sub-page URLs when Chrome keeps sender.url at the initial document URL', () => {
    const h = scannerHarness();
    const scanId = vm.runInContext("getState(7).scanId ||= 'spa-scan'", h.context);

    // Chrome MV3 keeps sender.url at '/' after history.pushState('/pricing') while sender.tab.url updates.
    h.listeners.message(
      { action: 'findings', findings: [], scanComplete: true, scanId },
      { url: 'https://example.test/', tab: { id: 7, url: 'https://example.test/pricing' } },
      () => {},
    );
    assert.equal(state(h).url, 'https://example.test/pricing');
    assert.equal(h.runtimeMessages.at(-1).url, 'https://example.test/pricing');

    // A same-origin snapshot URL from the content script is preserved if the SPA moves mid-scan.
    h.listeners.message(
      { action: 'findings', findings: [], scanComplete: true, scanId, url: 'https://example.test/page-a?tab=1' },
      { url: 'https://example.test/', tab: { id: 7, url: 'https://example.test/page-b' } },
      () => {},
    );
    assert.equal(state(h).url, 'https://example.test/page-a?tab=1');

    // Cross-origin or non-HTTP(S) reported URLs are ignored in favor of the browser-supplied tab URL.
    for (const bad of ['https://evil.test/spoof', 'javascript:alert(1)', 'file:///etc/passwd']) {
      h.listeners.message(
        { action: 'findings', findings: [], scanComplete: true, scanId, url: bad },
        { url: 'https://example.test/', tab: { id: 7, url: 'https://example.test/pricing' } },
        () => {},
      );
      assert.equal(state(h).url, 'https://example.test/pricing', `rejects ${bad}`);
    }
  });

  it('invalidates cached copy data while scanning and after failure', async () => {
    const h = scannerHarness();
    report(h, [{ findings: [{ name: 'Old finding' }] }]);
    await vm.runInContext('sendScanToTab(7)', h.context);
    assert.equal(state(h).findings.length, 0);
    assert.equal(state(h).scanning, true);
    assert.equal(state(h).scanComplete, false);
    assert.ok(h.runtimeMessages.some(message => message.action === 'scan-started' && message.tabId === 7));
    report(h, [{ findings: [{ name: 'Old finding' }] }]);
    h.listeners.message({ action: 'detector-error', scanId: state(h).scanId, message: 'Snapshot failed' }, { tab: { id: 7 } }, () => {});
    assert.equal(state(h).scanComplete, false);
    assert.equal(state(h).findings.length, 0);
    assert.equal(state(h).scanning, false);
    assert.equal(state(h).scanError, 'Snapshot failed');
  });

  it('reports scan delivery failure and clears pending state for a reopened popup', async () => {
    const h = scannerHarness({ failScanDelivery: true });
    await vm.runInContext('sendScanToTab(7)', h.context);
    assert.equal(state(h).scanning, false);
    assert.equal(state(h).scanComplete, false);
    assert.match(state(h).scanError, /Receiving end does not exist/);
    assert.ok(h.runtimeMessages.some(message => message.action === 'scan-failed' && message.tabId === 7));
  });

  it('clears source URL and scan state on top-level navigation and notifies the popup', () => {
    const h = scannerHarness();
    report(h);
    h.listeners.navigation({ tabId: 7, frameId: 2 });
    assert.equal(state(h).scanComplete, true);
    h.listeners.navigation({ tabId: 7, frameId: 0 });
    assert.equal(state(h).scanComplete, false);
    assert.equal(state(h).url, '');
    assert.ok(h.runtimeMessages.some(message => message.action === 'navigated' && message.tabId === 7));
  });
});

// Exercise the real content script across the offscreen protocol, including a
// delayed image read. No generated detector code is replaced in production.
function contentScanHarness({ visual = true, fail = false, startScan = true, url = 'https://example.test/' } = {}) {
  const messages = [];
  const windowListeners = new Map();
  const timers = [];
  let listener;
  let releaseImage;
  const image = new Promise(resolve => { releaseImage = resolve; });
  let step = 0;
  const initial = [{ selector: '#text', findings: [] }];
  const final = [{ selector: '#text', findings: [{ type: 'low-contrast' }] }];
  const overlay = { remove() {}, clearOverlays() {}, highlight() {}, setFirstScanDone() {}, showPageBanner() {} };
  const location = { href: url };
  const context = vm.createContext({
    window: {
      __impeccableSnapshot: {
        capture: () => ({ json: '{}', elements: {}, stats: { elements: 1, bytes: 2, ms: 0 } }),
        visualIO: () => ({ loadImage: () => image }),
      },
      __impeccableCreateOverlay: () => overlay,
      addEventListener(type, fn) {
        if (!windowListeners.has(type)) windowListeners.set(type, []);
        windowListeners.get(type).push(fn);
      },
    },
    Event, document: { body: { classList: { toggle() {} } }, documentElement: {}, addEventListener() {}, dispatchEvent() {} },
    location, performance,
    setTimeout(fn, delay) { timers.push({ fn, delay }); },
    chrome: { runtime: {
      onMessage: { addListener(fn) { listener = fn; } },
      async sendMessage(msg) {
        messages.push(msg);
        if (msg.action === 'antipatterns') return { antipatterns: [] };
        if (msg.action === 'scan-start') return { stage: 'findings', groups: [], serialized: initial };
        if (msg.action === 'scan-continue') {
          if (!visual) return { done: true };
          if (++step === 1) return { ask: { io: { kind: 'loadImage', src: '/slow.png' } } };
          if (fail) return { error: 'Image read failed' };
          if (step === 2) return { stage: 'visual', groups: [], added: [], serialized: final };
          return { done: true };
        }
      },
    } },
  });
  vm.runInContext(readFileSync(path.join(ROOT, 'extension/content/content-script.js'), 'utf8'), context);
  if (startScan) listener({ action: 'scan' }, {}, () => {});
  return {
    messages,
    releaseImage,
    listener,
    location,
    fire(type) { for (const fn of windowListeners.get(type) ?? []) fn(); },
    flushTimers() { for (const { fn } of timers.splice(0)) fn(); },
  };
}
const nextTurn = () => new Promise(resolve => setImmediate(resolve));

describe('content script scan completion', () => {
  it('keeps delayed image findings partial and publishes a complete final report', async () => {
    const h = contentScanHarness();
    await nextTurn();
    let reports = h.messages.filter(m => m.action === 'findings');
    assert.equal(reports.length, 1);
    assert.equal(reports[0].scanComplete, false);
    h.releaseImage({});
    await nextTurn();
    reports = h.messages.filter(m => m.action === 'findings');
    assert.deepEqual(reports.map(m => m.scanComplete), [false, false, true]);
    assert.equal(reports.at(-1).findings[0].findings[0].type, 'low-contrast');
  });

  it('completes when the core skips visual checks', async () => {
    const h = contentScanHarness({ visual: false });
    await nextTurn();
    assert.deepEqual(h.messages.filter(m => m.action === 'findings').map(m => m.scanComplete), [false, true]);
  });

  it('never marks a failed visual pass complete', async () => {
    const h = contentScanHarness({ fail: true });
    await nextTurn();
    h.releaseImage({});
    await nextTurn();
    assert.equal(h.messages.some(m => m.scanComplete), false);
    assert.equal(h.messages.find(m => m.action === 'detector-error').message, 'Image read failed');
  });

  it('keeps the snapshot URL on every findings report if the SPA navigates mid-scan', async () => {
    const h = contentScanHarness({ startScan: false, url: 'https://example.test/' });
    // Simulate pushState to a sub-page before scanning starts.
    h.location.href = 'https://example.test/pricing?plan=pro';
    h.listener({ action: 'scan', scanId: 'spa-1' }, {}, () => {});
    await nextTurn();
    // Navigate again while the delayed image pass is still pending.
    h.location.href = 'https://example.test/about';
    h.releaseImage({});
    await nextTurn();
    const reports = h.messages.filter(m => m.action === 'findings');
    assert.equal(reports.length, 3);
    assert.deepEqual(reports.map(m => m.url), [
      'https://example.test/pricing?plan=pro',
      'https://example.test/pricing?plan=pro',
      'https://example.test/pricing?plan=pro',
    ]);
  });

  it('triggers SPA re-scan when navigating Back to the initial URL after scanning a pushState sub-page', async () => {
    const h = contentScanHarness({ startScan: false, url: 'https://example.test/' });
    h.location.href = 'https://example.test/pricing';
    h.listener({ action: 'scan', scanId: 'spa-2' }, {}, () => {});
    await nextTurn();
    h.releaseImage({});
    await nextTurn();
    // Navigating Back returns location.href to the initial URL loaded at script startup.
    h.location.href = 'https://example.test/';
    h.fire('popstate');
    h.flushTimers();
    assert.ok(h.messages.some(m => m.action === 'scan'));
  });
});


describe('replacement scan isolation', () => {
  function state(h) { return vm.runInContext('getState(7)', h.context); }
  function deliver(h, scanId, action = 'findings') {
    h.listeners.message({ action, scanId, scanComplete: true, findings: [{ selector: scanId, findings: [] }], message: 'Old scan failed' }, { url: 'https://example.test/', tab: { id: 7 } }, () => {});
  }

  it('ignores old and untagged reports and errors after a restart', async () => {
    const h = scannerHarness();
    await vm.runInContext('sendScanToTab(7)', h.context);
    const first = h.tabMessages.at(-1).scanId;
    await vm.runInContext('sendScanToTab(7)', h.context);
    const second = h.tabMessages.at(-1).scanId;
    assert.ok(first);
    assert.notEqual(first, second);
    deliver(h, first);
    deliver(h, undefined);
    assert.equal(state(h).scanComplete, false);
    deliver(h, second);
    for (const id of [first, undefined]) {
      deliver(h, id);
      deliver(h, id, 'detector-error');
    }
    assert.equal(state(h).scanComplete, true);
    assert.equal(state(h).findings[0].selector, second);
    assert.equal(state(h).scanError, null);
  });

  it('ignores a late scan-message rejection after the replacement completes', async () => {
    let rejectFirst;
    let calls = 0;
    const h = scannerHarness({ deliverScan: () => ++calls === 1 ? new Promise((_, reject) => { rejectFirst = reject; }) : undefined });
    const first = vm.runInContext('sendScanToTab(7)', h.context);
    await nextTurn();
    await vm.runInContext('sendScanToTab(7)', h.context);
    const id = h.tabMessages.at(-1).scanId;
    deliver(h, id);
    rejectFirst(new Error('Old channel closed'));
    await first;
    assert.equal(state(h).scanComplete, true);
    assert.equal(state(h).scanError, null);
    assert.equal(state(h).findings[0].selector, id);
  });

  it('does not dispatch an old scan whose injection completes after its replacement', async () => {
    let releaseFirst;
    let calls = 0;
    const h = scannerHarness({ inject: () => ++calls === 1 ? new Promise(resolve => { releaseFirst = resolve; }) : undefined });
    const first = vm.runInContext('sendScanToTab(7)', h.context);
    await nextTurn();
    await vm.runInContext('sendScanToTab(7)', h.context);
    const id = h.tabMessages.at(-1).scanId;
    deliver(h, id);
    releaseFirst();
    await first;
    assert.equal(h.tabMessages.filter(m => m.action === 'scan').length, 1);
    assert.equal(state(h).scanComplete, true);
    assert.equal(state(h).scanId, id);
  });

  it('recovers a surviving page scan after a worker restart', async () => {
    const h = scannerHarness({ recoverScan: () => 'surviving' });
    deliver(h, 'surviving');
    await nextTurn();
    assert.equal(state(h).scanComplete, true);
    assert.equal(state(h).findings[0].selector, 'surviving');
    assert.equal(state(h).scanId, 'surviving');
  });

  it('does not recover an old document or override a newly started scan', async () => {
    const oldPage = scannerHarness({ recoverScan: () => 'current-document' });
    deliver(oldPage, 'old-document');
    await nextTurn();
    assert.equal(state(oldPage).scanComplete, false);
    let release;
    const h = scannerHarness({ recoverScan: () => new Promise(resolve => { release = resolve; }) });
    deliver(h, 'old');
    await nextTurn();
    await vm.runInContext('sendScanToTab(7)', h.context);
    const id = h.tabMessages.at(-1).scanId;
    release('old');
    await nextTurn();
    assert.equal(state(h).scanId, id);
    assert.equal(state(h).scanComplete, false);
    deliver(h, id);
    assert.equal(state(h).scanComplete, true);
  });

  it('coalesces worker recovery so partial and final reports keep their order', async () => {
    let release;
    let queries = 0;
    const h = scannerHarness({ recoverScan: () => { queries++; return new Promise(resolve => { release = resolve; }); } });
    h.listeners.message({ action: 'findings', scanId: 'surviving', scanComplete: false, findings: [] }, { tab: { id: 7 } }, () => {});
    deliver(h, 'surviving');
    await nextTurn();
    assert.equal(queries, 1);
    release('surviving');
    await nextTurn();
    assert.equal(state(h).scanComplete, true);
    assert.equal(state(h).findings[0].selector, 'surviving');
  });

  it('recovers current errors but never recovers across navigation', async () => {
    const failed = scannerHarness({ recoverScan: () => 'surviving' });
    deliver(failed, 'surviving', 'detector-error');
    await nextTurn();
    assert.equal(state(failed).scanError, 'Old scan failed');
    let release;
    const h = scannerHarness({ recoverScan: () => new Promise(resolve => { release = resolve; }) });
    deliver(h, 'old');
    await nextTurn();
    h.listeners.navigation({ tabId: 7, frameId: 0 });
    release('old');
    await nextTurn();
    assert.equal(state(h).scanId, null);
    assert.equal(state(h).findings.length, 0);
  });

  it('cancels destroyed tab sessions even before this worker has state', () => {
    const h = scannerHarness();
    h.listeners.navigation({ tabId: 7, frameId: 0 });
    h.listeners.removed(8);
    assert.deepEqual(h.runtimeMessages.filter(m => m.action === 'scan-cancel-tab').map(m => m.tabId), [7, 8]);
  });

  it('does not accept reports after navigation invalidates their scan', async () => {
    const h = scannerHarness();
    await vm.runInContext('sendScanToTab(7)', h.context);
    const id = h.tabMessages.at(-1).scanId;
    h.listeners.navigation({ tabId: 7, frameId: 0 });
    deliver(h, id);
    assert.equal(state(h).scanComplete, false);
    assert.equal(state(h).findings.length, 0);
  });
});

function restartHarness({ rejectImage = false, replacementWaits = false } = {}) {
  const messages = [];
  let listener;
  let finishImage;
  const oldImage = new Promise((resolve, reject) => { finishImage = () => rejectImage ? reject(new Error('old image failed')) : resolve({}); });
  let starts = 0;
  let stage = 0;
  const overlay = { clearOverlays() {}, highlight() {}, setFirstScanDone() {}, showPageBanner() {} };
  const context = vm.createContext({
    window: {
      __impeccableSnapshot: {
        capture: () => ({ json: '{}', elements: {}, stats: { elements: 1, bytes: 2, ms: 0 } }),
        visualIO: () => ({ loadImage: src => src === 'old' ? oldImage : new Promise(() => {}) }),
      },
      __impeccableCreateOverlay: () => overlay, addEventListener() {},
    },
    Event, document: { body: { classList: { toggle() {} } }, documentElement: {}, addEventListener() {}, dispatchEvent() {} },
    location: { href: 'https://example.test/' }, performance, setTimeout() {},
    chrome: { runtime: {
      onMessage: { addListener(fn) { listener = fn; } },
      async sendMessage(msg) {
        messages.push(msg);
        if (msg.action === 'antipatterns') return { antipatterns: [] };
        if (msg.action === 'scan-start') {
          starts++; stage = 0;
          return { stage: 'findings', groups: [], serialized: [{ selector: `scan-${starts}`, findings: [] }] };
        }
        if (msg.action === 'scan-continue') {
          if (++stage === 1 && (starts === 1 || replacementWaits)) return { ask: { io: { kind: 'loadImage', src: starts === 1 ? 'old' : 'new' } } };
          if (stage > 2) return { error: 'no such session' };
          return { done: true };
        }
      },
    } },
  });
  vm.runInContext(readFileSync(path.join(ROOT, 'extension/content/content-script.js'), 'utf8'), context);
  return { messages, finishImage, scan: id => listener({ action: 'scan', scanId: id }, {}, () => {}) };
}

for (const options of [{}, { rejectImage: true }, { replacementWaits: true }]) {
  it(`stops the old image continuation after restart: ${JSON.stringify(options)}`, async () => {
    const h = restartHarness(options);
    h.scan('old');
    await nextTurn();
    h.scan('new');
    await nextTurn();
    const starts = h.messages.filter(m => m.action === 'scan-start');
    assert.notEqual(starts[0].session, starts[1].session);
    const count = h.messages.filter(m => m.action === 'scan-continue').length;
    h.finishImage();
    await nextTurn();
    assert.equal(h.messages.filter(m => m.action === 'scan-continue').length, count);
    assert.equal(h.messages.some(m => m.action === 'detector-error'), false);
    const complete = h.messages.filter(m => m.action === 'findings' && m.scanComplete);
    assert.equal(complete.length, options.replacementWaits ? 0 : 1);
    if (complete.length) assert.equal(complete[0].scanId, 'new');
  });
}


for (const byTab of [false, true]) it(`canceling a parked lazy session releases the real offscreen queue (byTab=${byTab})`, async () => {
  let listener;
  const wasm = {
    snapshot_load: () => 1, snapshot_has_needs: () => false,
    collect_browser_findings: () => JSON.stringify({ groups: [], pageLevel: [] }),
    snapshot_unknown_style_props: () => '[]', serialize_findings: () => '[]', snapshot_clear() {},
    visual_contrast_result_el: () => 0,
  };
  const context = vm.createContext({
    performance,
    __impeccableLoadCore: async () => wasm,
    __visualContrastMode: () => false,
    createVisualContrast: io => ({ analyzeVisualContrastCandidate: async () => io.loadImage('/slow.png') }),
    chrome: { runtime: { onMessage: { addListener(fn) { listener = fn; } } } },
  });
  vm.runInContext(readFileSync(path.join(ROOT, 'browser-bundle/60-offscreen.js'), 'utf8'), context);
  const send = msg => new Promise(resolve => {
    const pending = listener({ target: 'impeccable-offscreen', ...msg }, { tab: { id: msg.session === 'tab-two' ? 2 : 1 } }, resolve);
    if (!pending) resolve(undefined);
  });
  const lazy = await send({ action: 'analyze-candidate', session: 'tab-one-lazy', snapshot: '{}' });
  assert.equal(lazy.ask.io.kind, 'loadImage');
  const queued = byTab ? send({ action: 'analyze-candidate', session: 'tab-one-queued', snapshot: '{}' }) : null;
  let next;
  const other = send({ action: 'scan-start', session: 'tab-two', snapshot: '{}' }).then(value => { next = value; });
  await nextTurn();
  assert.equal(next, undefined);
  const cancelled = await send(byTab ? { action: 'scan-cancel-tab', tabId: 1 } : { action: 'scan-cancel', session: 'tab-one-lazy' });
  assert.equal(cancelled?.ok, true);
  if (queued) assert.equal((await queued).superseded, true);
  const late = await send({ action: 'scan-continue', session: 'tab-one-lazy', answer: {} });
  assert.equal(late.error, 'no such session');
  await nextTurn();
  assert.equal(next?.stage, 'findings');
  await other;
  const done = await send({ action: 'scan-continue', session: 'tab-two', answer: {} });
  assert.equal(done.done, true);
});

function lazyCandidatesHarness() {
  const messages = [];
  const elements = ['a', 'b'].map(name => ({ name, localName: 'p', childNodes: [], getRootNode: () => ({}) }));
  const sessions = new Map();
  const observers = [];
  const events = {};
  const location = { href: 'https://example.test/' };
  let listener;
  let generation = 0;
  let captureNumber = 0;
  let releaseImage;
  const blocked = new Promise(resolve => { releaseImage = resolve; });
  const overlay = { remove() {}, clearOverlays() {}, highlight() {}, setFirstScanDone() {}, showPageBanner() {} };
  const context = vm.createContext({
    performance, location,
    requestAnimationFrame: fn => setImmediate(fn),
    setTimeout() {},
    IntersectionObserver: class {
      constructor(callback) { this.callback = callback; observers.push(this); }
      observe() {} unobserve() {} disconnect() {}
    },
    Event, document: { body: { classList: { toggle() {} } }, documentElement: {}, addEventListener() {}, dispatchEvent() {}, querySelector: selector => elements[selector === '#a' ? 0 : 1] },
    window: {
      addEventListener: (name, fn) => { events[name] = fn; },
      __impeccableCreateOverlay: () => overlay,
      __impeccableSnapshot: {
        capture() {
          const sequence = ++captureNumber;
          return { json: JSON.stringify({ sequence }), sequence, elements: { 1: elements[0], 2: elements[1] }, stats: { elements: 2, bytes: 2, ms: 0 } };
        },
        idOf: el => elements.indexOf(el) + 1,
        queryAll: selector => [elements[selector === '#a' ? 0 : 1]],
        answer: (_ask, cap) => ({ sequence: cap.sequence }),
        visualIO: cap => ({ loadImage: () => generation === 1 ? blocked : Promise.resolve({ sequence: cap.sequence }) }),
      },
    },
    chrome: { runtime: {
      onMessage: { addListener(fn) { listener = fn; } },
      async sendMessage(msg) {
        messages.push(msg);
        if (msg.action === 'antipatterns') return { antipatterns: [] };
        if (msg.action === 'scan-start') {
          generation++;
          sessions.set(msg.session, { stage: 0 });
          return { stage: 'findings', groups: [], serialized: [] };
        }
        if (msg.action === 'analyze-candidate') {
          sessions.set(msg.session, { candidate: msg, stage: 0 });
          return { ask: { hitTests: [[0, 0]] } };
        }
        if (msg.action === 'scan-continue') {
          const session = sessions.get(msg.session);
          if (!session.candidate) {
            if (++session.stage === 1) return { stage: 'visual', groups: [], added: [], serialized: [], lazy: [{ selector: '#a' }, { selector: '#b' }] };
            return { done: true };
          }
          if (++session.stage === 1) {
            assert.equal(msg.answer.sequence, JSON.parse(session.candidate.snapshot).sequence, 'candidate answers must use its own capture');
            return { ask: { io: { kind: 'loadImage', src: '/candidate.png' } } };
          }
          const el = session.candidate.candidate.selector === '#a' ? 1 : 2;
          const groups = [...session.candidate.groups, { el, findings: [{ type: 'low-contrast' }] }];
          return { el, groups, serialized: groups.map(group => ({ selector: group.el === 1 ? '#a' : '#b', findings: group.findings })) };
        }
        return { ok: true };
      },
    } },
  });
  vm.runInContext(readFileSync(path.join(ROOT, 'extension/content/content-script.js'), 'utf8'), context);
  return {
    messages, releaseImage,
    scan: id => listener({ action: 'scan', scanId: id }, {}, () => {}),
    navigate() { location.href += '#next'; events.hashchange(); },
    visible: () => observers.at(-1).callback(elements.map(target => ({ target, isIntersecting: true }))),
  };
}
const settleLazy = async () => { for (let i = 0; i < 8; i++) await nextTurn(); };

it('serializes visible lazy candidates and preserves both findings', async () => {
  const h = lazyCandidatesHarness();
  h.scan('first');
  await settleLazy();
  h.visible();
  await settleLazy();
  assert.equal(h.messages.filter(m => m.action === 'analyze-candidate').length, 1, 'the second candidate must wait for the first IO');
  const prepare = h.messages.findIndex(m => m.action === 'prepare-rule-core');
  assert(prepare >= 0 && prepare < h.messages.findIndex(m => m.action === 'analyze-candidate'), 'restore the host before a deferred request');
  h.releaseImage({});
  await settleLazy();
  assert.deepEqual(h.messages.filter(m => m.action === 'findings').at(-1).findings.map(f => f.selector), ['#a', '#b']);
  assert.equal(h.messages.some(m => m.action === 'detector-error'), false);
});

for (const invalidation of ['restart', 'navigate']) it(`a blocked old lazy queue cannot block the next scan after ${invalidation}`, async () => {
  const h = lazyCandidatesHarness();
  h.scan('first');
  await settleLazy();
  h.visible();
  await settleLazy();
  if (invalidation !== 'restart') h[invalidation]();
  h.scan('second');
  await settleLazy();
  h.visible();
  await settleLazy();
  const reports = h.messages.filter(m => m.action === 'findings' && m.scanId === 'second');
  assert.deepEqual(reports.at(-1).findings.map(f => f.selector), ['#a', '#b']);
  const before = h.messages.length;
  h.releaseImage({});
  await settleLazy();
  assert.equal(h.messages.length, before, 'a stale queued candidate must not start after old IO resolves');
});

describe('deferred rule-core preparation after background restart', () => {
  for (const firefox of [false, true]) it(`restores the current deferred scan host (Firefox=${firefox})`, async () => {
    const h = scannerHarness({ firefox, existingHost: !firefox, recoverScan: () => 'surviving' });
    const result = await vm.runInContext("prepareRuleCore(7, 'surviving')", h.context);
    assert.equal(result.ok, true);
    assert.equal(h.creates(), firefox ? 1 : 0);
    assert.equal(h.tabMessages.filter(m => m.action === 'scan').length, 0, 'do not replace the surviving scan');
  });

  it('reports deferred host failure through the message handler and retries', async () => {
    const h = scannerHarness({ firefox: true, failFirstCreate: true, recoverScan: () => 'surviving' });
    const prepare = () => new Promise(resolve => h.listeners.message(
      { action: 'prepare-rule-core', scanId: 'surviving' }, { tab: { id: 7 } }, resolve,
    ));
    assert.match((await prepare()).error, /host creation failed/);
    assert.equal((await prepare()).ok, true);
    assert.equal(h.creates(), 2);
  });

  it('does not start a host for a stale document', async () => {
    const h = scannerHarness({ firefox: true, recoverScan: () => 'current' });
    const result = await vm.runInContext("prepareRuleCore(7, 'old')", h.context);
    assert.equal(result.superseded, true);
    assert.equal(h.creates(), 0);
  });

  it('invalidates deferred preparation when navigation happens during host startup', async () => {
    let release;
    const h = scannerHarness({ firefox: true, recoverScan: () => 'surviving', ping: () => new Promise(resolve => { release = resolve; }) });
    const ready = vm.runInContext("prepareRuleCore(7, 'surviving')", h.context);
    await nextTurn();
    h.listeners.navigation({ tabId: 7, frameId: 0 });
    release({ ok: true });
    assert.equal((await ready).superseded, true);
  });
});

// The side panel's and the popup's findings list outline an element on hover and bring it into view on a click.
describe('extension findings list on the page', () => {
  it('forwards highlight, reveal and unhighlight to the tab they name', async () => {
    const h = scannerHarness();
    for (const msg of [{ action: 'highlight', tabId: 7, selector: '.hero h1' }, { action: 'reveal', tabId: 7, selector: '.hero h1' }, { action: 'unhighlight', tabId: 7 }]) {
      h.listeners.message(msg, {}, () => {});
    }
    await new Promise(resolve => setImmediate(resolve));
    assert.deepEqual(h.tabMessages, [
      { tabId: 7, action: 'highlight', selector: '.hero h1' },
      { tabId: 7, action: 'reveal', selector: '.hero h1' },
      { tabId: 7, action: 'unhighlight' },
    ]);
  });
});

// The instruments (align, optical): the panel or popup asks the worker, the tab measures,
// the offscreen core runs the instrument over the tab's capture.
describe('extension instruments', () => {
  const measurement = { schema: 1, instrument: 'align', findings: [{ check: 'align.left' }] };
  // Objects made in a vm context have that context's prototypes.
  const plain = (value) => JSON.parse(JSON.stringify(value));
  const ask = (h, msg, sender) => new Promise(resolve => h.listeners.message(msg, sender, resolve)).then(plain);

  it('answers the panel with the tab\'s measurement and refuses a page', async () => {
    const h = scannerHarness({ existingHost: true, measure: (m) => ({ measurement: { ...measurement, instrument: m.instrument } }) });
    const panel = { id: 'test', url: 'moz-extension://test/walks/panel/panel.html' };
    assert.deepEqual(await ask(h, { action: 'align', tabId: 7 }, panel), { ok: true, measurement });
    assert.deepEqual(await ask(h, { action: 'optical', tabId: 7 }, panel), { ok: true, measurement: { ...measurement, instrument: 'optical' } });
    const page = { id: 'test', url: 'https://example.test/', tab: { id: 7 } };
    assert.deepEqual(await ask(h, { action: 'align', tabId: 7 }, page), { ok: false, why: 'origin' });
    assert.deepEqual(h.tabMessages.filter(m => m.action === 'measure').map(m => m.instrument), ['align', 'optical']);
    assert.equal(h.tabMessages.some(m => m.action === 'scan'), false, 'measuring starts no scan');
  });

  // Check (REN-3110): a scan that completes at once, then align and optical; `hold` keeps align waiting until released.
  function checkHarness({ hold = null, scanNever = false, findings = [], stats = undefined, shown = { ok: true, rows: [] } } = {}) {
    const h = scannerHarness({
      existingHost: true,
      deliverScan: (m) => {
        if (!scanNever) setImmediate(() => h.listeners.message({ action: 'findings', scanId: m.scanId, scanComplete: true, findings, ...(stats ? { stats } : {}) }, { tab: { id: 7 }, url: 'https://example.test/' }, () => {}));
        return { ok: true };
      },
      // A scan that never ends holds the core: a measurement queued behind it never answers either.
      measure: async (m) => { if (scanNever) await new Promise(() => {}); if (hold && m.instrument === 'align') await hold; return { measurement: { schema: 1, findings: [] } }; },
      answer: (m) => (m.action === 'check-show' ? shown : m.action === 'check-quiet' || m.action === 'align-clear' ? { ok: true } : undefined),
    });
    return h;
  }
  const panel = { id: 'test', url: 'moz-extension://test/walks/panel/panel.html' };
  const until = async (ok) => { for (let n = 0; n < 200 && !ok(); n += 1) await new Promise((r) => setTimeout(r, 5)); };

  it('puts an abandoned check on no page: leaving Check while it measures wins', async () => {
    let release;
    const h = checkHarness({ hold: new Promise((r) => { release = r; }) });
    const checking = ask(h, { action: 'check', tabId: 7 }, panel);
    await until(() => h.tabMessages.some((m) => m.action === 'measure'));
    h.listeners.message({ action: 'align-clear', tabId: 7 }, panel, () => {});
    release();
    assert.equal((await checking).why, 'replaced');
    assert.equal(h.tabMessages.some((m) => m.action === 'check-show'), false, 'no rows put back on the page');
  });

  // REN-3145: Loop's pick runs a check on its own element, under the person's eyes.
  it('checks a pick quietly: the page is quiet before the scan, the badge moves once, and rows keep where they are', async () => {
    const box = { x: 10, y: 400, w: 120, h: 40 };
    const h = checkHarness({ shown: { ok: true, rows: [{ n: 1, kind: 'alignment', what: 'Left edge is off', fix: '2px →', where: '.card h3', detail: '', box }] } });
    const badges = [];
    h.context.chrome.action.setBadgeText = async ({ text }) => { badges.push(text); };
    const answer = await h.context.impeccableLooks.check(7, { selector: '.card' });
    const order = h.tabMessages.map((m) => m.action);
    assert.ok(order.indexOf('check-quiet') > -1 && order.indexOf('check-quiet') < order.indexOf('scan'), 'quiet before the scan');
    assert.deepEqual(badges, [''], 'the badge shows the page once, at the end');
    assert.deepEqual(answer.rows.map((r) => r.box), [box]);
  });

  // Catches (REN-3145, Paul's Loop answer 01a25907) a pick's design check read from a list the core folded ("(and 10
  // more)"): a pick asks for every element of each rule, a page scan doesn't, and a list the core cut short is said as
  // design not checked, never as fine or shown partial.
  it('asks the core for every element on a pick, and never calls a cut-short list whole', async () => {
    const h = checkHarness();
    await h.context.impeccableLooks.check(7, { selector: '.card' });
    await h.context.impeccableLooks.check(7, {});
    assert.deepEqual(h.tabMessages.filter((m) => m.action === 'scan').map((m) => m.config.unfoldRepeats === true), [true, false]);
    const partial = [{ selector: '.card p', findings: [{ type: 'low-contrast', name: 'Low contrast text', detail: '2.4:1' }] }];
    const cutHarness = checkHarness({ findings: partial, stats: { truncated: true } });
    const cut = await cutHarness.context.impeccableLooks.check(7, { selector: '.card' });
    assert.deepEqual([cut.checked.includes('design'), cut.missed.includes('design')], [false, true]);
    assert.deepEqual([...(cutHarness.tabMessages.find((m) => m.action === 'check-show')?.found.detector ?? ['missing'])], [], 'truncated findings never reach the page while design is reported missed');
  });

  it('lets a navigation during a pick\'s check clear the badge', async () => {
    const h = checkHarness({ scanNever: true });
    const badges = [];
    h.context.chrome.action.setBadgeText = async ({ text }) => { badges.push(text); };
    const real = h.context.Date;
    let now = 0;
    h.context.Date = { now: () => now };
    const checking = h.context.impeccableLooks.check(7, { selector: '.card' });
    await until(() => h.tabMessages.some((m) => m.action === 'scan'));
    h.listeners.navigation({ frameId: 0, tabId: 7 });
    assert.deepEqual(badges, [''], 'the new page shows unscanned');
    // Past the check's deadline, so its measurements behind the cut-short scan end now.
    now = 61_000;
    await checking;
    h.context.Date = real;
  });

  // Catches (Greptile on #1976) Live letting go of its pick's check and cancelling a newer one the side panel started.
  it('clears only the check Live started, never a newer one', async () => {
    const h = checkHarness({ shown: { ok: true, unsure: false, rows: [] } });
    await h.context.impeccableLooks.check(7, { selector: '.card' });
    const lives = h.context.impeccableLooks.checkTurn(7);
    await h.context.impeccableLooks.check(7, { selector: '.card' });
    const clears = () => h.tabMessages.filter((m) => m.action === 'align-clear').length;
    const before = clears();
    assert.equal(await h.context.impeccableLooks.clearCheck(7, lives), null, 'a newer check owns the page');
    assert.equal(clears(), before, 'its marks stay');
    await h.context.impeccableLooks.clearCheck(7, h.context.impeccableLooks.checkTurn(7));
    assert.equal(clears(), before + 1, 'the newest check is cleared when it is the one named');
  });

  // The panel's own word as it closes can be lost (seen in Chrome 152), which left Align check's marks on the page.
  it('takes the side panel’s check off the page when the panel closes, never another’s', async () => {
    const h = checkHarness({ shown: { ok: true, unsure: false, rows: [] } });
    const { impeccableLooks: looks } = h.context;
    const clears = () => h.tabMessages.filter((m) => m.action === 'align-clear').length;
    const panelCheck = () => new Promise((done) => { h.listeners.message({ action: 'check', tabId: 7, design: false }, { id: 'test', url: 'moz-extension://test/walks/panel/panel.html?tab=7' }, done); });
    await panelCheck();
    let before = clears();
    await looks.panelClosed(7);
    assert.equal(clears(), before + 1);
    const cut = panelCheck();
    await looks.panelClosed(7);
    assert.equal((await cut).why, 'replaced', 'one still at work never draws');
    await panelCheck();
    await looks.check(7, { selector: '.card' });
    before = clears();
    assert.equal(await looks.panelClosed(7), null, 'an agent’s newer check stays');
    assert.equal(clears(), before);
    const woken = checkHarness({});
    await woken.context.impeccableLooks.panelClosed(7);
    assert.deepEqual(woken.tabMessages.map((m) => m.action).sort(), ['align-clear', 'set-overlays'], 'a worker started anew takes marks and outlines off too');
  });

  it('answers a pick that left the page as gone, and takes its quiet off', async () => {
    const h = checkHarness({ shown: { rows: [], gone: true } });
    const answer = await h.context.impeccableLooks.check(7, { selector: '.card' });
    assert.deepEqual([answer.ok, answer.why, answer.checked.length], [false, 'gone', 0]);
    assert.equal(h.tabMessages.at(-1).action, 'align-clear');
  });

  it('answers a check whose scan ran past the deadline as timed out, measuring nothing behind it', async () => {
    const h = checkHarness({ scanNever: true });
    const real = h.context.Date;
    let now = 0;
    h.context.Date = { now: () => now };
    const checking = ask(h, { action: 'check', tabId: 7 }, panel);
    await until(() => h.tabMessages.some((m) => m.action === 'scan'));
    now = 61_000;
    const answer = await checking;
    h.context.Date = real;
    assert.deepEqual([answer.ok, answer.why], [false, 'timeout']);
  });

  it('measures one capture with its facts and the page\'s target', async () => {
    let listener;
    const sent = [];
    const cap = { json: '{"v":1}', elements: [null], stats: { elements: 0, bytes: 7, ms: 0 } };
    const context = vm.createContext({
      window: {
        innerWidth: 1280, innerHeight: 800, addEventListener() {},
        __impeccableSnapshot: {
          capture(options) {
            const el = (...names) => ({ classList: { contains: (c) => names.includes(c) } });
            assert.equal(options.exclude(el('impeccable-overlay')), true, 'our outlines are not the page');
            assert.equal(options.exclude(el('impeccable-hidden')), false, 'the page body overlay.js marks still is');
            return cap;
          },
          instrumentFacts: (c) => { assert.equal(c, cap); return { dpr: 2, glyphs: [], drawn: [], centred_x: [] }; },
        },
        __impeccableCreateOverlay: () => ({}),
      },
      Event, document: { documentElement: { scrollWidth: 1280, scrollHeight: 3000 }, addEventListener() {}, dispatchEvent() {} },
      location: { href: 'https://example.test/docs?q=1#top' },
      performance, setTimeout() {},
      chrome: { runtime: {
        onMessage: { addListener(fn) { listener = fn; } },
        async sendMessage(msg) { sent.push(msg); return { measurement }; },
      } },
    });
    vm.runInContext(readFileSync(path.join(ROOT, 'extension/content/content-script.js'), 'utf8'), context);
    const answer = await new Promise(resolve => listener({ action: 'measure', instrument: 'optical' }, {}, resolve));
    assert.deepEqual(plain(answer), { measurement });
    assert.deepEqual(plain(sent), [{
      target: 'impeccable-offscreen', action: 'measure', instrument: 'optical', snapshot: '{"v":1}',
      facts: { dpr: 2, glyphs: [], drawn: [], centred_x: [] },
      page: { url: 'https://example.test/docs', viewport: { w: 1280, h: 800 }, document: { w: 1280, h: 3000 } },
    }]);
  });

  it('runs in the core over the snapshot it was sent, then clears it', async () => {
    let listener;
    const calls = [];
    const wasm = {
      snapshot_load: (json) => { calls.push(['load', json]); return 1; },
      measure_instrument_json: (name, facts, target) => { calls.push([name, JSON.parse(facts).dpr, JSON.parse(target).url]); return JSON.stringify(measurement); },
      snapshot_clear: () => calls.push(['clear']),
    };
    const context = vm.createContext({
      performance, __impeccableLoadCore: async () => wasm,
      chrome: { runtime: { onMessage: { addListener(fn) { listener = fn; } } } },
    });
    vm.runInContext(readFileSync(path.join(ROOT, 'browser-bundle/60-offscreen.js'), 'utf8'), context);
    const answer = await new Promise(resolve => listener(
      { target: 'impeccable-offscreen', action: 'measure', instrument: 'align', snapshot: '{"v":1}', facts: { dpr: 2 }, page: { url: 'https://example.test/' } }, { tab: { id: 7 } }, resolve,
    ));
    assert.deepEqual(plain(answer), { measurement });
    assert.deepEqual(calls, [['load', '{"v":1}'], ['align', 2, 'https://example.test/'], ['clear']]);
  });
});

describe('Slop check’s cards, open on a tab', () => {
  it('have the page told what is off their list, and the toolbar’s number without it until the next scan', async () => {
    const h = scannerHarness({ existingHost: true });
    const badges = [];
    h.context.chrome.action.setBadgeText = async ({ text }) => { badges.push(text); };
    await vm.runInContext('sendScanToTab(7)', h.context);
    const { scanId } = h.tabMessages.at(-1);
    const found = () => new Promise((resolve) => h.listeners.message({ action: 'findings', scanId, findings: [{ selector: 'p', findings: [{ type: 'x' }, { type: 'y' }] }], scanComplete: true }, { tab: { id: 7 } }, resolve));
    await found();
    const without = [['p', 'x', 'd']];
    h.listeners.message({ action: 'slop-cards', tabId: 7, without }, { id: 'test', url: 'https://example.test/', tab: { id: 7 } }, () => {});
    assert.deepEqual([badges.at(-1), h.tabMessages.at(-1).action], ['2', 'scan'], 'a page can’t say so');
    h.listeners.message({ action: 'slop-cards', tabId: 7, without }, { id: 'test', url: 'moz-extension://test/walks/panel/panel.html' }, () => {});
    assert.deepEqual([badges.at(-1), JSON.parse(JSON.stringify(h.tabMessages.at(-1)))], ['1', { tabId: 7, action: 'slop-cards', without }]);
    await vm.runInContext('sendScanToTab(7)', h.context);
    assert.equal(vm.runInContext('getState(7).removed', h.context), 0);
  });
});

// Heat map: the worker takes the page alone, the core scores it at CSS size, and the page gets the scores.
describe('Heat map’s scores', () => {
  const plain = (value) => JSON.parse(JSON.stringify(value));
  const panel = { id: 'test', url: 'moz-extension://test/walks/panel/panel.html' };
  const grid = { cell: 4, cols: 2, rows: 1, scores: 'AP8=' };
  function heat({ capture = async () => 'data:shot', scores = grid, still = true, active = () => true } = {}) {
    const h = scannerHarness({ existingHost: true, answer: (m) => ({ 'heat-prepare': { width: 8, height: 4, shot: 3 }, 'views-ready': { ok: true }, 'heat-scores': { ok: still } })[m.action] });
    const injected = [];
    h.context.chrome.tabs.get = async () => ({ id: 7, windowId: 1, active: active(h) });
    h.context.chrome.tabs.captureVisibleTab = capture;
    h.context.chrome.scripting.executeScript = async ({ files }) => { injected.push(...files); };
    const send = h.context.chrome.runtime.sendMessage;
    h.context.chrome.runtime.sendMessage = async (m) => (m.action === 'scores' ? (h.runtimeMessages.push(m), scores) : send(m));
    return { ...h, injected, ask: (action, sender = panel) => new Promise((resolve) => h.listeners.message({ action, tabId: 7 }, sender, resolve)).then(plain), steps: () => h.tabMessages.map((m) => m.action) };
  }

  it('come from one capture of the page alone, and go to the page with its number', async () => {
    const h = heat();
    assert.deepEqual([await h.ask('heat-open'), h.injected.map((file) => path.basename(file))], [{ ok: true }, ['views-overlay.js', 'select.js', 'heat-overlay.js']]);
    assert.deepEqual(await h.ask('heat'), { ok: true });
    assert.deepEqual(h.steps(), ['heat-prepare', 'views-ready', 'heat-scores']);
    assert.deepEqual(plain(h.runtimeMessages.find((m) => m.action === 'scores')), { target: 'impeccable-offscreen', action: 'scores', dataUrl: 'data:shot', width: 8, height: 4 });
    assert.deepEqual(plain(h.tabMessages.at(-1)), { tabId: 7, action: 'heat-scores', shot: 3, grid });
  });

  for (const [label, options, why, steps] of [
    ['a capture Chrome refuses', { capture: async () => { throw new Error('too many a second'); } }, 'capture', ['heat-prepare', 'views-ready']],
    ['a core that could not score it', { scores: { error: 'no scores' } }, 'draw', ['heat-prepare', 'views-ready']],
    ['a page that moved meanwhile', { still: false }, 'moved', ['heat-prepare', 'views-ready', 'heat-scores']],
    ['another tab in front', { active: () => false }, 'hidden', []],
    ['a switch of tab during the capture', { active: (h) => !h.tabMessages.some((m) => m.action === 'views-ready') }, 'hidden', ['heat-prepare', 'views-ready']],
  ]) {
    it(`are not shown after ${label}, and our own marks come back`, async () => {
      const h = heat(options);
      assert.deepEqual([await h.ask('heat'), h.steps()], [{ ok: false, why }, steps]);
    });
  }

  it('are for the panel alone', async () => {
    const h = heat();
    assert.deepEqual([await h.ask('heat', { id: 'test', url: 'https://example.test/', tab: { id: 7 } }), h.steps()], [{ ok: false, why: 'origin' }, []]);
  });

  for (const [label, out, answer] of [['the scores', JSON.stringify(grid), grid], ['an empty answer as a failure', '', { error: 'no scores' }]]) {
    it(`the core’s host draws the capture at CSS size and passes on ${label}`, async () => {
      let listener;
      const calls = [];
      const context = vm.createContext({
        performance, __impeccableLoadCore: async () => ({ weight_scores_json: (w, h, rgba) => { calls.push([w, h, rgba.length]); return out; } }),
        fetch: async () => ({ blob: async () => ({}) }), createImageBitmap: async () => ({ width: 16, height: 8, close() {} }),
        OffscreenCanvas: class { getContext() { return { drawImage: (_, ...at) => calls.push(at), getImageData: (_x, _y, w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }) }; } },
        chrome: { runtime: { onMessage: { addListener(fn) { listener = fn; } } } },
      });
      vm.runInContext(readFileSync(path.join(ROOT, 'browser-bundle/60-offscreen.js'), 'utf8'), context);
      const said = await new Promise((resolve) => listener({ target: 'impeccable-offscreen', action: 'scores', dataUrl: 'data:shot', width: 8, height: 4 }, {}, resolve));
      assert.deepEqual([plain(said), calls], [answer, [[0, 0, 8, 4], [8, 4, 128]]]);
    });
  }
});

describe('outlines on the page while Slop check is open', () => {
  const panel = { id: 'test', url: 'moz-extension://test/walks/panel/panel.html' };
  const settle = async () => { for (let n = 0; n < 30; n += 1) await new Promise((r) => setImmediate(r)); };
  /** Tabs 7 and 8 in one window, 9 in another. `told`: what the tabs heard since last asked. */
  function windows(options = {}) {
    const h = scannerHarness({ existingHost: true, ...options });
    const tabs = [{ id: 7, windowId: 1, active: true }, { id: 8, windowId: 1, active: false }, { id: 9, windowId: 2, active: true }];
    const front = (id) => { for (const tab of tabs) if (tab.windowId === 1) tab.active = tab.id === id; };
    const closePanel = async (id) => { await h.context.impeccableLooks.panelClosed(id); await settle(); };
    h.context.chrome.tabs.query = async ({ windowId }) => tabs.filter((tab) => tab.windowId === windowId);
    h.context.chrome.tabs.get = async (id) => tabs.find((tab) => tab.id === id);
    const say = async (message, from = panel) => { let answer; h.listeners.message(message, from, (said) => { answer = said; }); await settle(); return answer; };
    const told = () => h.tabMessages.splice(0).filter((m) => ['set-overlays', 'scan'].includes(m.action)).map((m) => [m.tabId, m.action, m.visible ?? m.outlines]);
    return { say, told, front, closePanel, close: (id) => h.listeners.removed(id), shown: async () => (await say({ action: 'get-state', tabId: 7 })).overlaysVisible };
  }
  const leave = { action: 'outlines', windowId: 1, tabId: 7, visible: false };

  it('hides them on every page of its window as it is left, and brings them back', async () => {
    const h = windows();
    await h.say({ action: 'scan', tabId: 7 });
    assert.deepEqual(h.told(), [[7, 'scan', undefined]]);
    await h.say(leave);
    assert.deepEqual([h.told(), await h.shown()], [[[7, 'set-overlays', false], [8, 'set-overlays', false]], false]);
    await h.say({ ...leave, visible: true });
    assert.deepEqual([h.told(), await h.shown()], [[[7, 'set-overlays', true], [8, 'set-overlays', true]], true]);
  });

  it('draws a scan still on its way hidden', async () => {
    let inject;
    const h = windows({ inject: () => new Promise((r) => { inject = r; }) });
    await h.say({ action: 'scan', tabId: 7 });
    await h.say(leave);
    inject();
    await settle();
    assert.deepEqual(h.told().at(-1), [7, 'scan', false]);
  });

  // The panel's own word as it closes can be lost (seen in Chrome 152), which left them on the page.
  it('puts them away on a tab whose panel closes, there alone, until Slop check is open there again', async () => {
    const h = windows();
    await h.say({ action: 'scan', tabId: 7 });
    h.told();
    await h.closePanel(7);
    assert.deepEqual([h.told(), await h.shown()], [[[7, 'set-overlays', false]], false]);
    await h.say({ action: 'disabled-rules-changed', tabId: 7 });
    assert.deepEqual(h.told(), [[7, 'scan', false]], 'a settings rescan draws none');
    h.front(8);
    await h.say({ action: 'outlines', windowId: 1, tabId: 8, visible: true });
    assert.deepEqual(h.told(), [[7, 'set-overlays', false], [8, 'set-overlays', true]], 'Slop check on another tab brings back its own');
    h.front(7);
    await h.say({ action: 'outlines', windowId: 1, tabId: 7, visible: true });
    assert.deepEqual([h.told()[0], await h.shown()], [[7, 'set-overlays', true], true]);
    await h.closePanel(7);
    h.told();
    await h.say({ action: 'scan', tabId: 7 });
    assert.deepEqual(h.told(), [[7, 'scan', true]], 'as does Scan pressed there');
  });

  it('draws a scan still on its way as its panel closes hidden', async () => {
    let inject;
    const h = windows({ inject: () => new Promise((r) => { inject = r; }) });
    await h.say({ action: 'scan', tabId: 7 });
    await h.closePanel(7);
    inject();
    await settle();
    assert.deepEqual(h.told().at(-1), [7, 'scan', false]);
  });

  it('shows them for a Scan pressed on another screen', async () => {
    const h = windows();
    await h.say(leave);
    h.told();
    await h.say({ action: 'scan', tabId: 7 });
    assert.deepEqual(h.told(), [[7, 'scan', true]]);
    await h.say({ action: 'disabled-rules-changed', tabId: 7 });
    assert.deepEqual(h.told(), [[7, 'scan', undefined]], 'a settings rescan leaves them');
  });

  it('never draws them for Check, which has its own spotlight', async () => {
    const h = windows();
    await h.say({ action: 'check', tabId: 7 });
    assert.deepEqual(h.told(), [[7, 'scan', false]]);
    h.close(7); // the check ends with its tab
  });

  it('keeps a page’s own rescan hidden while away, and takes no word from a page', async () => {
    const h = windows();
    const page = { id: 'test', tab: { id: 7 }, url: 'https://x.example/' };
    await h.say(leave);
    h.told();
    await h.say({ action: 'scan' }, page);
    assert.deepEqual(h.told(), [[7, 'scan', false]]);
    await h.say({ action: 'outlines', windowId: 1, visible: true }, page);
    assert.deepEqual(h.told(), []);
  });
});

/**
 * A page scrolled to 1,200 px for the scripts that draw over it: every way to scroll it, and anything written on its own
 * root or body, is recorded in `touched`. `paint` runs the frames asked for; `fire` sends a window event.
 */
function scrolledPage(...scripts) {
  const touched = [];
  const frames = [];
  const events = {};
  const heard = {};
  const sent = [];
  const made = [];
  const element = (tag) => {
    const classes = new Set();
    const node = {
      tag, children: [], attributes: {}, isConnected: false,
      style: { cssText: '', setProperty(name, value) { this[name] = value; } },
      classList: { add: (name) => classes.add(name), remove: (name) => classes.delete(name), toggle: (name, on) => (on ? classes.add(name) : classes.delete(name)), contains: (name) => classes.has(name) },
      setAttribute(name, value) { this.attributes[name] = value; },
      append(...kids) { for (const kid of kids) { kid.isConnected = true; kid.parent = this; this.children.push(kid); } },
      remove() { this.isConnected = false; if (this.parent) this.parent.children = this.parent.children.filter((kid) => kid !== this); },
      attachShadow() { return element('#shadow'); },
      getContext: () => ({}),
      focus() { touched.push(`${tag}.focus`); },
    };
    for (const scroll of ['scrollIntoView', 'scrollTo', 'scrollBy', 'scroll']) node[scroll] = () => touched.push(`${tag}.${scroll}`);
    made.push(node);
    return node;
  };
  // The page's own root and body take children, and report anything else done to them.
  const guarded = (tag) => new Proxy(Object.assign(element(tag), { scrollTop: 1200, scrollLeft: 0 }), {
    get(target, name) { if (['style', 'classList', 'setAttribute'].includes(name)) touched.push(`${tag}.${name}`); return target[name]; },
    set(target, name, value) { if (name !== 'children') touched.push(`${tag}.${name}`); target[name] = value; return true; },
  });
  const root = guarded('html');
  const document = { documentElement: root, scrollingElement: root, body: guarded('body'), createElement: element, createElementNS: (_, tag) => element(tag) };
  const on = (name) => ({ addListener(callback) { heard[name] = callback; } });
  const timers = new Map();
  const context = vm.createContext({
    document, innerWidth: 1280, innerHeight: 800, scrollX: 0, scrollY: 1200,
    scrollTo: () => touched.push('scrollTo'), scrollBy: () => touched.push('scrollBy'), scroll: () => touched.push('scroll'),
    requestAnimationFrame: (callback) => frames.push(callback), cancelAnimationFrame: (id) => { frames[id - 1] = () => {}; },
    setTimeout: (callback, ms) => { const id = timers.size + 1; timers.set(id, { callback, ms }); return id; }, clearTimeout: (id) => timers.delete(id), setInterval: () => 1, clearInterval() {}, location: new URL('https://example.test/'),
    addEventListener: (type, callback) => { events[type] = callback; }, removeEventListener: (type) => { delete events[type]; },
    chrome: { runtime: { onConnect: on('connect'), onMessage: on('message'), async sendMessage(message) { sent.push(message); } } },
  });
  for (const script of scripts) vm.runInContext(readFileSync(path.join(ROOT, 'extension/content', script), 'utf8'), context);
  const paint = () => { for (let n = 0; n < frames.length; n += 1) { const frame = frames[n]; frames[n] = () => {}; frame(); } };
  return {
    context, root, touched, heard, sent, made, events, timers, paint,
    scroll: (to) => { context.scrollY = to; events.scroll?.({ type: 'scroll', target: document }); },
    /** The message's answer, with the frames it waits for painted. */
    ask: async (message) => { let answer; heard.message(message, {}, (said) => { answer = said; }); for (let n = 0; n < 3; n += 1) { paint(); await new Promise((r) => setImmediate(r)); } return answer; },
    at: () => [context.scrollX, context.scrollY, root.scrollTop],
  };
}

// The page seemed to jump as Squint or Notan came on: a picture of the top of the page was laid over one scrolled down.
describe('Squint and Notan keep the page where it is scrolled', () => {
  it('Focus check: on, switched, off and let go, with a live filter and never a picture', async () => {
    const page = scrolledPage('select.js', 'focus-overlay.js');
    const { touched, at } = page;
    const port = { name: 'impeccable-focus', onMessage: { addListener(callback) { port.say = callback; } }, onDisconnect: { addListener(callback) { port.drop = callback; } } };
    assert.deepEqual({ ...(await page.ask({ action: 'focus-prepare' })) }, { width: 1280, height: 800 });
    page.heard.connect(port);
    const veils = () => page.made.filter((node) => ['squint', 'notan'].includes(node.className) && node.classList.contains('on')).map((node) => node.className);
    for (const [view, on] of [['squint', ['squint']], ['notan', ['notan']], ['squint', ['squint']], [null, []], ['notan', ['notan']]]) {
      port.say({ view, tones: [70, 160] });
      page.paint();
      assert.deepEqual([view, veils(), at(), touched], [view, on, [0, 1200, 1200], []]);
    }
    const hosts = page.root.children;
    assert.deepEqual(hosts.map((host) => host.tag), ['impeccable-focus'], 'one host for every look');
    assert.match(hosts[0].style.cssText, /position:fixed.*pointer-events:none/, 'out of the page’s flow, and the page still scrolls under it');
    assert.equal(hosts[0].children.some((node) => ['img', 'canvas'].includes(node.tag)), false);
    page.scroll(1500);
    assert.deepEqual(veils(), ['notan'], 'the look stays on as the page scrolls');
    port.drop();
    assert.deepEqual([page.root.children, at()[1], touched], [[], 1500, []], 'the panel letting go takes it off');
  });

  it('Scan’s Views: a picture of where the page was is never shown once it has scrolled', async () => {
    const page = scrolledPage('views-overlay.js');
    const cover = () => page.made.find((node) => node.tag === 'img');
    const shown = () => cover()?.classList.contains('on') ?? false;
    const { shot } = await page.ask({ action: 'views-prepare' });
    await page.ask({ action: 'views-ready' });
    for (const dataUrl of ['data:squint', 'data:notan']) {
      await page.ask({ action: 'views-show', dataUrl, shot });
      assert.deepEqual([shown(), cover().src, page.at(), page.touched], [true, dataUrl, [0, 1200, 1200], []]);
    }
    page.scroll(1500);
    assert.equal(shown(), false, 'off at once');
    await page.ask({ action: 'views-show', dataUrl: 'data:late', shot });
    assert.deepEqual([shown(), cover().src], [false, 'data:notan']);
    const rest = [...page.timers.values()].find((timer) => timer.ms === 200);
    rest.callback();
    assert.deepEqual(page.sent.map((message) => message.action), ['views-moved'], 'at rest, the panel is told to draw them again');
    const again = await page.ask({ action: 'views-prepare' });
    await page.ask({ action: 'views-show', dataUrl: 'data:here', shot: again.shot });
    assert.deepEqual([shown(), cover().src, page.at()[1], page.touched], [true, 'data:here', 1500, []]);
  });
});
