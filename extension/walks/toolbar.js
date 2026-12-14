// The toolbar icon opens the side panel for the current tab only, so opening it once never follows the person onto
// every other tab or new page in the window. Firefox has no side panel and keeps the popup
// (scripts/lib/extension-manifests.js). While a walk is paused at a sign-in, or was ended because walks were
// switched off, its hover text says so: Chrome draws it, so no page can fake it.
import { COPY } from './panel/copy.js';
import { onView } from './store.js';

const MANIFEST = chrome.runtime.getManifest();
const TITLE = MANIFEST.action?.default_title ?? MANIFEST.name;
const PANEL_PATH = MANIFEST.side_panel?.default_path ?? 'walks/panel/panel.html';
let title = null;

/** Open tab-scoped panel ports, keyed by tabId so the toolbar icon toggles cleanly and close disables the tab. */
const openTabs = new Map();

// Keep the global window-wide side panel disabled so Chrome never carries the panel across every tab and page.
// Handle toolbar clicks explicitly via action.onClicked to enable and open the panel for the clicked tab alone.
void Promise.resolve(chrome.sidePanel?.setOptions?.({ enabled: false })).catch(() => undefined);
void Promise.resolve(chrome.sidePanel?.setPanelBehavior?.({ openPanelOnActionClick: false })).catch(() => undefined);

/** Enables and opens the side panel for one tab only, synchronously so Chrome keeps the user gesture. */
export function openTabPanel(tabId) {
  if (!Number.isInteger(tabId) || !chrome.sidePanel?.open) return Promise.resolve(false);
  void Promise.resolve(chrome.sidePanel.setOptions?.({ tabId, path: PANEL_PATH, enabled: true })).catch(() => undefined);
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
  });
  port.onDisconnect?.addListener(() => {
    if (tabId === null) return;
    if (openTabs.get(tabId) === port) {
      openTabs.delete(tabId);
      void Promise.resolve(chrome.sidePanel?.setOptions?.({ tabId, enabled: false })).catch(() => undefined);
    }
  });
});

chrome.tabs?.onRemoved?.addListener((tabId) => {
  openTabs.delete(tabId);
});

onView((view) => {
  const off = view.state === 'failed' && view.failure?.reason === 'switched-off';
  const now = view.state === 'paused' && view.held === 'sign-in' ? (view.pictured ? COPY.signInPictured : COPY.signIn) : off ? COPY.failed['switched-off'] : TITLE;
  if (now !== title) {
    title = now;
    void chrome.action.setTitle({ title: now }).catch(() => undefined);
  }
});
