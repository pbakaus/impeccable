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

onView((view) => {
  const asking = Boolean(view.ask && view.ask.kind !== 'site');
  if (asking && !badged) {
    badged = true;
    void Promise.resolve(chrome.action.setBadgeText({ text: ASK_BADGE })).catch(() => undefined);
    void Promise.resolve(chrome.action.setBadgeBackgroundColor({ color: ASK_BG })).catch(() => undefined);
    if (typeof chrome.action.setBadgeTextColor === 'function') {
      void Promise.resolve(chrome.action.setBadgeTextColor({ color: ASK_INK })).catch(() => undefined);
    }
  } else if (!asking && badged) {
    badged = false;
    void Promise.resolve(chrome.action.setBadgeText({ text: '' })).catch(() => undefined);
  }
  const now = titleFor(view);
  if (now !== title) {
    title = now;
    void Promise.resolve(chrome.action.setTitle({ title: now })).catch(() => undefined);
  }
});

// Clear a stale '!' badge if Chrome terminated the worker mid-ask and restarted it.
if (typeof chrome.action.getBadgeText === 'function') {
  void ready.then(() => {
    if (badged) return;
    return Promise.resolve(chrome.action.getBadgeText({})).then((text) => {
      if (!badged && text === ASK_BADGE) return chrome.action.setBadgeText({ text: '' });
    });
  }).catch(() => undefined);
}
