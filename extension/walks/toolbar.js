// The toolbar icon opens the side panel for the current tab only, so opening it once never follows the person onto
// every other tab or new page in the window. Firefox has no side panel and keeps the popup
// (scripts/lib/extension-manifests.js). While a walk is paused at a sign-in, waiting on a Yes/No question, or ended
// because walks were switched off, its hover text says so (and a waiting question badges the icon in amber): Chrome
// draws both, so no page can fake them.
import { COPY } from './panel/copy.js';
import { onView, ready } from './store.js';

const MANIFEST = chrome.runtime.getManifest();
const TITLE = MANIFEST.action?.default_title ?? MANIFEST.name;
const PANEL_PATH = MANIFEST.side_panel?.default_path ?? 'walks/panel/panel.html';
const ASK_BADGE = '!';
// Loud amber with dark ink (~9.7:1 contrast), distinct from Slop check's kinpaku gold finding counts.
const ASK_BG = '#f59e0b';
const ASK_INK = '#0b0903';
let title = null;
let badged = false;
let askEpoch = 0;
let cleanupNeeded = typeof chrome.action.getBadgeText === 'function';
/** Tabs whose pre-existing tab-specific badge (from before a worker restart) was temporarily overridden with '!'. */
const overridden = new Map();

/** Open tab-scoped panel ports, keyed by tabId so the toolbar icon toggles cleanly and close disables the tab. */
const openTabs = new Map();
let panelChanged = () => undefined;
/** Whether a tab's side panel is open. */
export const panelIsOpen = (tabId) => openTabs.has(tabId);
/** What to do when a tab's side panel opens or closes. */
export function whenPanelChanges(act) { panelChanged = act; }

// Keep the global window-wide side panel disabled so Chrome never carries the panel across every tab and page.
// Handle toolbar clicks explicitly via action.onClicked to enable and open the panel for the clicked tab alone.
void Promise.resolve(chrome.sidePanel?.setOptions?.({ enabled: false })).catch(() => undefined);
void Promise.resolve(chrome.sidePanel?.setPanelBehavior?.({ openPanelOnActionClick: false })).catch(() => undefined);

/** Enables and opens the side panel for one tab only, synchronously so Chrome keeps the user gesture. */
export function openTabPanel(tabId) {
  if (!Number.isInteger(tabId) || !chrome.sidePanel?.open) return Promise.resolve(false);
  // The panel reads its tab from its address: by the time it looks, another may be in front.
  void Promise.resolve(chrome.sidePanel.setOptions?.({ tabId, path: `${PANEL_PATH}?tab=${tabId}`, enabled: true })).catch(() => undefined);
  return Promise.resolve(chrome.sidePanel.open({ tabId })).then(
    () => true,
    () => {
      if (!openTabs.has(tabId)) void Promise.resolve(chrome.sidePanel?.setOptions?.({ tabId, enabled: false })).catch(() => undefined);
      return false;
    },
  );
}

/** Disables and closes a tab-scoped side panel, with a port/window fallback for Chrome builds without sidePanel.close. */
export function closeTabPanel(tabId, windowId = null) {
  const port = Number.isInteger(tabId) ? openTabs.get(tabId) : null;
  if (Number.isInteger(tabId)) {
    openTabs.delete(tabId);
    panelChanged();
    void Promise.resolve(chrome.sidePanel?.setOptions?.({ tabId, enabled: false })).catch(() => undefined);
  }
  if (typeof chrome.sidePanel?.close === 'function') {
    const target = Number.isInteger(tabId) ? { tabId } : Number.isInteger(windowId) ? { windowId } : null;
    if (target) void Promise.resolve(chrome.sidePanel.close(target)).catch(() => undefined);
    return;
  }
  if (port) {
    try { port.postMessage({ close: true }); } catch { /* already closed */ }
    return;
  }
  if (Number.isInteger(windowId)) void Promise.resolve(chrome.runtime.sendMessage({ agentPanel: 'close', windowId })).catch(() => undefined);
}

chrome.action?.onClicked?.addListener((tab) => {
  if (!Number.isInteger(tab?.id)) return;
  if (openTabs.has(tab.id)) closeTabPanel(tab.id, tab.windowId);
  else void openTabPanel(tab.id);
});

chrome.runtime?.onConnect?.addListener((port) => {
  if (port?.name !== 'panel-tab') return;
  let tabId = null;
  port.onMessage?.addListener((message) => {
    if (!Number.isInteger(message?.tabId)) return;
    if (tabId !== null && tabId !== message.tabId && openTabs.get(tabId) === port) openTabs.delete(tabId);
    tabId = message.tabId;
    openTabs.set(tabId, port);
    panelChanged();
  });
  port.onDisconnect?.addListener(() => {
    if (tabId === null) return;
    // Closed, unless a newer panel has the tab already: its Align check's marks go too.
    if ((openTabs.get(tabId) ?? port) === port) void Promise.resolve(globalThis.impeccableLooks?.panelClosed(tabId)).catch(() => undefined);
    if (openTabs.get(tabId) === port) {
      openTabs.delete(tabId);
      panelChanged();
      void Promise.resolve(chrome.sidePanel?.setOptions?.({ tabId, enabled: false })).catch(() => undefined);
    }
  });
});

chrome.tabs?.onRemoved?.addListener((tabId) => {
  openTabs.delete(tabId);
  overridden.delete(tabId);
});

const titleFor = (view) => {
  if (view.ask && view.ask.kind !== 'site') {
    return view.ask.kind === 'go'
      ? COPY.ask.go(view.who?.name, view.ask.what)
      : (view.ask.what ? `${COPY.ask.title} ${view.ask.what}` : COPY.ask.title);
  }
  if (view.state === 'paused' && view.held === 'sign-in') return view.pictured ? COPY.signInPictured : COPY.signIn;
  if (view.state === 'failed' && view.failure?.reason === 'switched-off') return COPY.failed['switched-off'];
  return TITLE;
};

function paintBadge(badge, tabId) {
  const scope = typeof tabId === 'number' ? { tabId } : {};
  const setText = Promise.resolve(chrome.action.setBadgeText({ text: badge.text, ...scope })).catch(() => undefined);
  void Promise.resolve(chrome.action.setBadgeBackgroundColor({ color: badge.color, ...scope })).catch(() => undefined);
  if (typeof chrome.action.setBadgeTextColor === 'function') {
    void Promise.resolve(chrome.action.setBadgeTextColor({ color: badge.textColor, ...scope })).catch(() => undefined);
  }
  return setText;
}

// Chrome lets any tab-specific badge (including '' from a 0-finding scan) hide the global badge. Tabs tracked in the
// current worker's service-worker.js are refreshed via globalThis.impeccableBadges; any surviving per-tab override from
// before a worker restart is detected after the global '!' lands and restored once the question clears.
async function overrideHiddenTabs(epoch, badge, globalReady) {
  if (typeof chrome.tabs?.query !== 'function' || typeof chrome.action.getBadgeText !== 'function') return;
  await globalReady;
  if (epoch !== askEpoch || !badged) return;
  const tabs = await Promise.resolve(chrome.tabs.query({})).catch(() => []);
  for (const tab of tabs ?? []) {
    if (epoch !== askEpoch || !badged) return;
    if (typeof tab?.id !== 'number' || globalThis.impeccableBadges?.hasTab(tab.id)) continue;
    const text = await Promise.resolve(chrome.action.getBadgeText({ tabId: tab.id })).catch(() => ASK_BADGE);
    if (epoch !== askEpoch || !badged) return;
    if (text === ASK_BADGE) continue;
    const color = typeof chrome.action.getBadgeBackgroundColor === 'function'
      ? await Promise.resolve(chrome.action.getBadgeBackgroundColor({ tabId: tab.id })).catch(() => null)
      : null;
    const textColor = typeof chrome.action.getBadgeTextColor === 'function'
      ? await Promise.resolve(chrome.action.getBadgeTextColor({ tabId: tab.id })).catch(() => null)
      : null;
    if (epoch !== askEpoch || !badged) return;
    if (globalThis.impeccableBadges?.hasTab(tab.id)) continue;
    overridden.set(tab.id, { text, color, textColor });
    paintBadge(badge, tab.id);
  }
}

function restoreOverriddenTabs() {
  for (const [tabId, prev] of overridden) {
    overridden.delete(tabId);
    if (globalThis.impeccableBadges?.hasTab(tabId)) continue;
    void Promise.resolve(chrome.action.setBadgeText({ text: prev.text, tabId })).catch(() => undefined);
    if (prev.color) void Promise.resolve(chrome.action.setBadgeBackgroundColor({ color: prev.color, tabId })).catch(() => undefined);
    if (prev.textColor && typeof chrome.action.setBadgeTextColor === 'function') {
      void Promise.resolve(chrome.action.setBadgeTextColor({ color: prev.textColor, tabId })).catch(() => undefined);
    }
  }
}

onView((view) => {
  const asking = Boolean(view.ask && view.ask.kind !== 'site');
  if (asking && !badged) {
    badged = true;
    const epoch = ++askEpoch;
    const badge = { text: ASK_BADGE, color: ASK_BG, textColor: ASK_INK };
    const globalReady = paintBadge(badge);
    globalThis.impeccableBadges?.setAsk(badge);
    void overrideHiddenTabs(epoch, badge, globalReady);
  } else if (!asking && badged) {
    badged = false;
    askEpoch += 1;
    void Promise.resolve(chrome.action.setBadgeText({ text: '' })).catch(() => undefined);
    globalThis.impeccableBadges?.setAsk(null);
    restoreOverriddenTabs();
    if (cleanupNeeded) void clearStaleAskBadges();
  }
  const now = titleFor(view);
  if (now !== title) {
    title = now;
    void Promise.resolve(chrome.action.setTitle({ title: now })).catch(() => undefined);
  }
});

// Clear any stale global or per-tab '!' badge left if Chrome terminated the worker mid-ask; if a new question
// interrupts the sweep before it finishes, cleanupNeeded stays true and resumes once that question settles.
// Only skip tabs whose badge was genuinely refreshed in this worker (hasBadgedTab), not tabs merely entered via
// get-state before cleanup ran.
async function clearStaleAskBadges() {
  if (!cleanupNeeded || badged || typeof chrome.action.getBadgeText !== 'function') return;
  const globalText = await Promise.resolve(chrome.action.getBadgeText({})).catch(() => '');
  if (badged) return;
  if (globalText === ASK_BADGE) {
    await Promise.resolve(chrome.action.setBadgeText({ text: '' })).catch(() => undefined);
  }
  if (typeof chrome.tabs?.query === 'function') {
    const tabs = await Promise.resolve(chrome.tabs.query({})).catch(() => []);
    for (const tab of tabs ?? []) {
      if (badged) return;
      if (typeof tab?.id !== 'number' || globalThis.impeccableBadges?.hasBadgedTab?.(tab.id)) continue;
      const tabText = await Promise.resolve(chrome.action.getBadgeText({ tabId: tab.id })).catch(() => '');
      if (badged) return;
      if (globalThis.impeccableBadges?.hasBadgedTab?.(tab.id)) continue;
      if (tabText === ASK_BADGE) {
        await Promise.resolve(chrome.action.setBadgeText({ text: '', tabId: tab.id })).catch(() => undefined);
      }
    }
  }
  if (!badged) cleanupNeeded = false;
}

if (cleanupNeeded) void ready.then(() => clearStaleAskBadges()).catch(() => undefined);
