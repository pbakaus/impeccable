// The toolbar icon opens the side panel, always: the panel is the whole extension in Chrome (the decider, 18 Nov), the
// detector's Scan, the account, journeys and an agent's questions alike. Firefox has no side panel and keeps the
// popup (scripts/lib/extension-manifests.js). While a walk is paused at a sign-in, waiting on a Yes/No question, or
// ended because walks were switched off, its hover text says so (and a waiting question badges the icon in amber):
// Chrome draws both, so no page can fake them.
import { COPY } from './panel/copy.js';
import { onView, ready } from './store.js';

const MANIFEST = chrome.runtime.getManifest();
const TITLE = MANIFEST.action?.default_title ?? MANIFEST.name;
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

void Promise.resolve(chrome.sidePanel?.setOptions?.({ enabled: true })).catch(() => undefined);
void Promise.resolve(chrome.sidePanel?.setPanelBehavior?.({ openPanelOnActionClick: true })).catch(() => undefined);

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
      if (typeof tab?.id !== 'number' || globalThis.impeccableBadges?.hasTab(tab.id)) continue;
      const tabText = await Promise.resolve(chrome.action.getBadgeText({ tabId: tab.id })).catch(() => '');
      if (badged) return;
      if (tabText === ASK_BADGE) {
        await Promise.resolve(chrome.action.setBadgeText({ text: '', tabId: tab.id })).catch(() => undefined);
      }
    }
  }
  if (!badged) cleanupNeeded = false;
}

if (cleanupNeeded) void ready.then(() => clearStaleAskBadges()).catch(() => undefined);
