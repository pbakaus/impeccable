/**
 * Impeccable DevTools Extension - Service Worker
 *
 * Routes messages between popup, DevTools panel, and content scripts.
 * Maintains per-tab state and updates the badge. Also owns the offscreen
 * document that hosts the WebAssembly rule core (a background-page iframe in
 * Firefox): the content script measures the page (a snapshot), that document
 * runs the rules over it, and the content script draws the result. Neither the
 * popup nor the DevTools panel see any of that; their messages are unchanged.
 */

// Per-tab state: { tabId: { findings, overlaysVisible, injected } }
const tabState = new Map();

// Active DevTools panel connections: { tabId: Set<port> }
const panelPorts = new Map();

const OFFSCREEN_URL = 'offscreen/offscreen.html';

function getState(tabId) {
  if (!tabState.has(tabId)) {
    tabState.set(tabId, { findings: [], url: '', scanId: undefined, scanComplete: false, scanning: false, scanError: null, overlaysVisible: true, injected: false, csInjected: false });
  }
  return tabState.get(tabId);
}

// A page can outlive Chrome's worker. Ask the current document for its scan ID
// only when this worker has no identity yet; null means explicitly invalidated.
const scanRecoveries = new WeakMap();
async function acceptScanMessage(tabId, scanId, apply) {
  if (!scanId) return;
  const state = getState(tabId);
  if (state.scanId === undefined) {
    let recovery = scanRecoveries.get(state);
    if (!recovery) {
      recovery = (async () => {
        try {
          const current = await chrome.tabs.sendMessage(tabId, { action: 'get-scan-id' });
          if (tabState.get(tabId) === state && state.scanId === undefined && current?.scanId) {
            state.scanId = current.scanId;
            state.csInjected = true;
          }
        } catch { /* the page or its content script is gone */ }
      })();
      scanRecoveries.set(state, recovery);
      void recovery.finally(() => scanRecoveries.delete(state));
    }
    await recovery;
  }
  if (tabState.get(tabId) === state && state.scanId === scanId) return apply(state);
}

// Firefox unloads the core iframe with its event page. Deferred work can
// outlive that page, so restore its host before sending a new core request.
async function prepareRuleCore(tabId, scanId) {
  const result = await acceptScanMessage(tabId, scanId, async (state) => {
    await ensureOffscreenDocument();
    return tabState.get(tabId) === state && state.scanId === scanId
      ? { ok: true } : { superseded: true };
  });
  return result || { superseded: true };
}

function cancelTabScans(tabId) {
  return chrome.runtime.sendMessage({ target: 'impeccable-offscreen', action: 'scan-cancel-tab', tabId }).catch(() => {});
}

function updateBadge(tabId) {
  const state = tabState.get(tabId);
  // Count total anti-pattern findings (an element may carry several), matching
  // the popup and DevTools panel rather than the flagged-element count.
  const count = state?.findings?.reduce((sum, f) => sum + (f.findings?.length || 0), 0) || 0;
  const text = count > 0 ? String(count) : '';
  chrome.action.setBadgeText({ text, tabId }).catch(() => {});
  // The detector's own tag: kinpaku gold (--ks-kinpaku, oklch(84% 0.19 80.46))
  // carrying dark ink (--ks-on-gold), the same pair the page overlay's label
  // and the panel's count use. Chrome's default badge text is white, which
  // does not clear 4.5:1 on gold; the ink pair measures about 11.8:1.
  chrome.action.setBadgeBackgroundColor({ color: '#ffba00', tabId }).catch(() => {});
  // setBadgeTextColor landed in Chrome 110 and is missing on older Chromium
  // and on Firefox's action API, so both the method and its return value are
  // checked: an optional call on a missing method returns undefined, and
  // .catch on undefined raises a TypeError that would escape updateBadge
  // into whatever asked for the update. The gold badge reads fine without
  // this call; all it fixes is Chrome's default white badge text.
  if (typeof chrome.action.setBadgeTextColor === 'function') {
    const pending = chrome.action.setBadgeTextColor({ color: '#0b0903', tabId });
    if (pending && typeof pending.catch === 'function') pending.catch(() => {});
  }
}

function notifyPanels(tabId, message) {
  const ports = panelPorts.get(tabId);
  if (ports) {
    for (const port of ports) {
      try { port.postMessage(message); } catch { /* port disconnected */ }
    }
  }
}

async function getSettings() {
  return chrome.storage.sync.get({
    disabledRules: [],
    lineLengthMode: 'strict', // 'strict' = 80, 'lax' = 120
    spotlightBlur: true,      // dim/blur the page on hover-highlight
    autoScan: 'panel',        // 'panel' = scan when Impeccable UI opens, 'devtools' = scan when DevTools opens
  });
}

async function buildScanConfig() {
  const { disabledRules, lineLengthMode, spotlightBlur } = await getSettings();
  const config = {};
  if (disabledRules.length) config.disabledRules = disabledRules;
  config.lineLengthMax = lineLengthMode === 'lax' ? 120 : 80;
  config.spotlightBlur = spotlightBlur;
  return config;
}

// One rule-core document per extension, loaded lazily on the first scan.
// Chrome's service worker uses an offscreen document. Firefox has a DOM-backed
// background event page instead, so it can host the same extension document in
// a hidden iframe. Both keep WASM under the extension CSP, not the scanned page's.
let offscreenReady = null;
async function ensureOffscreenDocument() {
  if (offscreenReady) return offscreenReady;
  offscreenReady = (async () => {
    if (typeof chrome.offscreen?.createDocument === 'function') {
      const contexts = await chrome.runtime.getContexts({
        contextTypes: ['OFFSCREEN_DOCUMENT'],
        documentUrls: [chrome.runtime.getURL(OFFSCREEN_URL)],
      });
      if (contexts.length === 0) {
        await chrome.offscreen.createDocument({
          url: OFFSCREEN_URL,
          // The document exists to run WebAssembly, which no page-side world can
          // under a strict page CSP; WORKERS is the closest listed reason.
          reasons: ['WORKERS'],
          justification: 'Runs the WebAssembly anti-pattern rule core over a page snapshot; page Content-Security-Policies block WebAssembly in content-script and page worlds.',
        });
      }
    } else {
      // Firefox's getContexts exists, but OFFSCREEN_DOCUMENT is not a valid
      // context type there. Do not call it on this path.
      if (typeof document === 'undefined') throw new Error('No supported rule-core document host');
      if (!document.getElementById('impeccable-core')) {
        const frame = document.createElement('iframe');
        frame.id = 'impeccable-core';
        frame.hidden = true;
        frame.src = chrome.runtime.getURL(OFFSCREEN_URL);
        document.body.appendChild(frame);
      }
    }
    // Wait for the core to be instantiated so the first scan does not race it.
    for (let attempt = 0; attempt < 50; attempt++) {
      try {
        const r = await chrome.runtime.sendMessage({ target: 'impeccable-offscreen', action: 'ping' });
        if (r && r.ok) return true;
        if (r && r.error) throw new Error(r.error);
      } catch (err) {
        if (err && /Could not establish connection/.test(err.message || '')) {
          await new Promise(res => setTimeout(res, 50));
          continue;
        }
        throw err;
      }
      await new Promise(res => setTimeout(res, 50));
    }
    throw new Error('rule core did not answer');
  })();
  offscreenReady.catch(() => { offscreenReady = null; });
  return offscreenReady;
}

// Inject the content script on-demand. We removed the static content_scripts entry to
// minimize the always-on footprint; the script is only loaded when the user explicitly
// engages with the extension (DevTools panel/sidebar opened, popup scan, etc).
// The three detector pieces (snapshot producer, overlay UI, content script)
// share the isolated world; each is idempotent.
async function ensureContentScriptInjected(tabId, scanId) {
  const state = getState(tabId);
  if (state.csInjected) return { ok: true };
  try {
    await chrome.scripting.executeScript({
      target: { tabId },
      files: ['detector/snapshot.js', 'detector/overlay.js', 'content/content-script.js'],
      injectImmediately: true,
    });
    if (tabState.get(tabId) === state && state.scanId === scanId) state.csInjected = true;
    return { ok: true };
  } catch (err) {
    // Common cause: chrome:// pages, the web store, the Chrome Web Store, or
    // file:// pages when "Allow access to file URLs" is off. Keep the real
    // error so the UI can explain what happened.
    return { ok: false, error: err?.message || String(err) };
  }
}

function reportScanFailure(tabId, message, scanId) {
  const state = tabState.get(tabId);
  if (!scanId || state?.scanId !== scanId) return;
  Object.assign(state, { findings: [], url: '', scanComplete: false, scanning: false, scanError: message });
  updateBadge(tabId);
  chrome.runtime.sendMessage({ action: 'scan-failed', tabId, message }).catch(() => {});
  notifyPanels(tabId, { action: 'scan-failed', message });
}

async function sendScanToTab(tabId) {
  const state = getState(tabId);
  const scanId = crypto.randomUUID();
  const isCurrent = () => tabState.get(tabId) === state && state.scanId === scanId;
  Object.assign(state, { scanId, findings: [], url: '', scanComplete: false, scanning: true, scanError: null });
  updateBadge(tabId);
  chrome.runtime.sendMessage({ action: 'scan-started', tabId }).catch(() => {});
  await cancelTabScans(tabId);
  if (!isCurrent()) return;
  const { ok, error } = await ensureContentScriptInjected(tabId, scanId);
  if (!isCurrent()) return;
  if (!ok) {
    // Injection was blocked. Tell an open popup why so it can stop showing
    // "Scanning..." and surface a hint. The popup may be closed, so ignore
    // delivery failures.
    let url = '';
    try { url = (await chrome.tabs.get(tabId))?.url || ''; } catch { /* tab gone */ }
    const message = url.startsWith('file:')
      ? 'Can’t scan local files. Enable “Allow access to file URLs” for Impeccable in chrome://extensions.'
      : `Couldn’t scan this page${error ? `: ${error}` : '.'}`;
    reportScanFailure(tabId, message, scanId);
    return;
  }
  try {
    await ensureOffscreenDocument();
  } catch (err) {
    reportScanFailure(tabId, `Couldn’t start the rule core: ${err?.message || err}`, scanId);
    return;
  }
  try {
    if (!isCurrent()) return;
    const config = await buildScanConfig();
    if (!isCurrent()) return;
    await chrome.tabs.sendMessage(tabId, { action: 'scan', config, scanId });
  } catch (err) {
    reportScanFailure(tabId, `Couldn’t start the scan: ${err?.message || err}`, scanId);
  }
}

// Handle messages from content scripts and popup
chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  // Content script <-> offscreen document traffic (snapshots, facts, results)
  // is addressed to the offscreen document; it answers, this worker stays out.
  if (msg && msg.target === 'impeccable-offscreen') return false;

  const tabId = msg.tabId || sender.tab?.id;

  if (msg.action === 'findings' && tabId) {
    void acceptScanMessage(tabId, msg.scanId, (state) => {
      state.findings = msg.findings || [];
      state.url = sender.url || sender.tab?.url || '';
      state.scanComplete = msg.scanComplete === true;
      state.scanning = !state.scanComplete;
      state.scanError = null;
      state.injected = true;
      if (msg.stats) state.stats = msg.stats;
      updateBadge(tabId);
      notifyPanels(tabId, { action: 'findings', findings: state.findings });
      // Broadcast for popup
      chrome.runtime.sendMessage({ action: 'findings-updated', tabId, findings: state.findings, url: state.url, scanComplete: state.scanComplete }).catch(() => {});
    }).then(() => sendResponse({ ok: true }));
  }

  else if (msg.action === 'prepare-rule-core' && tabId) {
    prepareRuleCore(tabId, msg.scanId).then(sendResponse, err => {
      sendResponse({ error: err?.message || String(err) });
    });
  }

  else if (msg.action === 'scan' && tabId) {
    sendScanToTab(tabId);
    sendResponse({ ok: true });
  }

  else if (msg.action === 'toggle-overlays' && tabId) {
    chrome.tabs.sendMessage(tabId, { action: 'toggle-overlays' }).catch(() => {});
    sendResponse({ ok: true });
  }

  // The side panel's and the popup's findings list (shared/findings-list.js): outline an element on hover, bring it
  // into view on a click, as the DevTools pane's port does.
  else if ((msg.action === 'highlight' || msg.action === 'reveal') && tabId) {
    chrome.tabs.sendMessage(tabId, { action: msg.action, selector: msg.selector }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'unhighlight' && tabId) {
    chrome.tabs.sendMessage(tabId, { action: 'unhighlight' }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'page-pointer-active' && tabId) {
    notifyPanels(tabId, { action: 'page-pointer-active' });
    // The side panel's list too: the cursor back on the page takes its outline off.
    chrome.runtime.sendMessage({ action: 'page-pointer-active', tabId }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'overlays-toggled' && tabId) {
    const state = getState(tabId);
    state.overlaysVisible = msg.visible;
    notifyPanels(tabId, { action: 'overlays-toggled', visible: msg.visible });
    chrome.runtime.sendMessage({ action: 'overlays-toggled-broadcast', tabId, visible: msg.visible }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'get-state' && tabId) {
    sendResponse(getState(tabId));
  }

  else if (msg.action === 'detector-error' && tabId) {
    // The content script could not complete a scan (snapshot too large, the
    // core refused the snapshot, ...). Tell the popup and any open panel.
    void acceptScanMessage(tabId, msg.scanId, () => {
      reportScanFailure(tabId, msg.message || 'The detector could not run on this page.', msg.scanId);
    }).then(() => sendResponse({ ok: true }));
  }

  else if (msg.action === 'disabled-rules-changed') {
    // Re-scan all tabs that have been injected
    for (const [tid, state] of tabState) {
      if (state.injected) sendScanToTab(tid);
    }
    sendResponse({ ok: true });
  }

  return true;
});

// Track which tabs have DevTools open (via the devtools.js lifecycle port)
const devtoolsTabs = new Set();

async function tearDownTab(tabId) {
  devtoolsTabs.delete(tabId);
  const activeState = getState(tabId);
  activeState.scanId = null;
  await cancelTabScans(tabId);
  if (tabState.get(tabId) !== activeState || activeState?.scanId !== null) return;
  // Send the remove command and await it — this keeps the SW alive long enough
  // to actually deliver the message (setTimeout doesn't survive SW termination in MV3).
  try {
    await chrome.tabs.sendMessage(tabId, { action: 'remove' });
  } catch { /* tab might be closed or content script gone */ }
  const state = tabState.get(tabId);
  if (state !== activeState || state?.scanId !== null) return;
  if (state) {
    state.findings = [];
    state.url = '';
    state.scanComplete = false;
    state.scanning = false;
    state.scanError = null;
    state.injected = false;
    state.csInjected = false;
  }
  updateBadge(tabId);
  panelPorts.delete(tabId);
}

// Handle long-lived connections from DevTools pages and panels
chrome.runtime.onConnect.addListener((port) => {
  // Lifecycle port from devtools.js -- tracks DevTools open/close
  if (port.name.startsWith('impeccable-devtools-')) {
    const tabId = parseInt(port.name.replace('impeccable-devtools-', ''), 10);
    devtoolsTabs.add(tabId);

    port.onMessage.addListener((msg) => {
      if (msg.action === 'scan') sendScanToTab(tabId);
      // 'ping' is just a keepalive; no action needed
    });

    port.onDisconnect.addListener(() => {
      // Tear down immediately — defer with setTimeout doesn't work reliably in MV3
      // because the SW can be terminated before the timer fires.
      tearDownTab(tabId);
    });
  }

  // Panel port from panel.js -- for forwarding findings/state
  if (port.name.startsWith('impeccable-panel-')) {
    const tabId = parseInt(port.name.replace('impeccable-panel-', ''), 10);
    if (!panelPorts.has(tabId)) panelPorts.set(tabId, new Set());
    panelPorts.get(tabId).add(port);

    // Send current state to newly connected panel
    const state = getState(tabId);
    port.postMessage({ action: 'state', ...state });

    // If no findings yet, the auto-scan from devtools.js may have been lost -- trigger one
    if (!state.findings.length) {
      sendScanToTab(tabId);
    }

    port.onMessage.addListener((msg) => {
      if (msg.action === 'scan') {
        sendScanToTab(tabId);
      } else if (msg.action === 'toggle-overlays') {
        chrome.tabs.sendMessage(tabId, { action: 'toggle-overlays' }).catch(() => {});
      } else if (msg.action === 'highlight') {
        chrome.tabs.sendMessage(tabId, { action: 'highlight', selector: msg.selector }).catch(() => {});
      } else if (msg.action === 'unhighlight') {
        chrome.tabs.sendMessage(tabId, { action: 'unhighlight' }).catch(() => {});
      }
    });

    port.onDisconnect.addListener(() => {
      panelPorts.get(tabId)?.delete(port);
      if (panelPorts.get(tabId)?.size === 0) panelPorts.delete(tabId);
    });
  }

  // Sidebar pane port (Elements panel sidebar) -- receives findings updates.
  // Connecting the sidebar is a strong signal of "user engaged with Impeccable"
  // so we trigger a scan if no findings exist yet (matches the panel port behavior).
  if (port.name.startsWith('impeccable-sidebar-')) {
    const tabId = parseInt(port.name.replace('impeccable-sidebar-', ''), 10);
    if (!panelPorts.has(tabId)) panelPorts.set(tabId, new Set());
    panelPorts.get(tabId).add(port);

    const state = getState(tabId);
    port.postMessage({ action: 'state', ...state });
    if (!state.findings.length) sendScanToTab(tabId);

    port.onDisconnect.addListener(() => {
      panelPorts.get(tabId)?.delete(port);
      if (panelPorts.get(tabId)?.size === 0) panelPorts.delete(tabId);
    });
  }
});

// On navigation, reset content-script state for any tracked tab (page reload destroys
// the content script regardless of which UI surfaced it). Auto-rescan is gated separately
// on DevTools being open AND the user having previously engaged.
chrome.webNavigation?.onCompleted?.addListener((details) => {
  if (details.frameId !== 0) return;
  void cancelTabScans(details.tabId);
  const state = tabState.get(details.tabId);
  if (!state) return;

  // Capture engagement state BEFORE clearing (used by the auto-rescan branch).
  const wasActive = state.injected || state.findings.length > 0;

  // Always clear: the content script is gone after reload, full stop. Skipping this when
  // DevTools wasn't open meant the popup-only flow saw a stale csInjected: true on the
  // second click and silently no-op'd against a tab that had no listener.
  state.scanId = null;
  state.findings = [];
  state.url = '';
  state.scanComplete = false;
  state.scanning = false;
  state.scanError = null;
  state.injected = false;
  state.csInjected = false;
  updateBadge(details.tabId);
  notifyPanels(details.tabId, { action: 'navigated' });
  chrome.runtime.sendMessage({ action: 'navigated', tabId: details.tabId }).catch(() => {});

  // Auto-rescan only when DevTools is the driver — the popup is user-triggered and
  // shouldn't fire scans the user didn't ask for.
  if (devtoolsTabs.has(details.tabId) && wasActive) {
    setTimeout(() => sendScanToTab(details.tabId), 300);
  }
});

// Clean up state when tabs close
chrome.tabs.onRemoved.addListener((tabId) => {
  void cancelTabScans(tabId);
  tabState.delete(tabId);
  panelPorts.delete(tabId);
});
