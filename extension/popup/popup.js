/**
 * Impeccable extension - the detector
 *
 * Firefox's popup and Chrome's side panel (walks/panel/panel.html `#panel-scan`, the same ids) both run this.
 * `#panel-scan`'s `data-state` says what shows:
 *   rest      the headline, Scan this page, and a few of the rules it checks (every open, every time)
 *   scanning  the same, the button working
 *   found     the count, the findings list (shared/findings-list.js), Copy for your agent, Hide outlines, Settings
 *   clean     nothing found, in one line, Scan again, and Settings
 *   loading   the page is still loading: one line saying so
 *   blocked   no extension can read this page (a browser page, the Web Store): Open a web page
 *   too-big   the page is past the capture's caps: one line saying so, as `loading` has it
 *   failed    the scan failed: one line why, and Scan again
 * Settings (found and clean) opens a section under the list: Longest line, the blur around a highlight, and the rules
 * turned off (an opened rule's own Turn this rule off adds one). Each change is saved to chrome.storage.sync, which the
 * worker reads for every scan (background/service-worker.js `getSettings`), and scans again.
 * Every id read here is in both pages (tests/extension-popup.test.mjs checks it).
 */

const root = document.getElementById('panel-scan');
const countDisplay = document.getElementById('count-display');
const countNumber = document.getElementById('count-number');
const countLabel = document.getElementById('count-label');
const btnScan = document.getElementById('btn-scan');
const scanLabel = document.getElementById('scan-label');
const btnToggle = document.getElementById('btn-toggle');
const btnCopyAll = document.getElementById('btn-copy-all');
const copyLabel = document.getElementById('copy-label');
const toggleLabel = document.getElementById('toggle-label');
const ruleChips = document.getElementById('rule-chips');
const findingsList = document.getElementById('findings-list');
// The one line: an error, why this page can't be scanned, or nothing.
const scanError = document.getElementById('scan-error');
const btnSettings = document.getElementById('btn-settings');
const prefs = document.getElementById('scan-prefs');
const line80 = document.getElementById('line-80');
const line120 = document.getElementById('line-120');
const blurSwitch = document.getElementById('blur-switch');
const rulesOff = document.getElementById('rules-off');
const rulesOffList = document.getElementById('rules-off-list');

const COPY_LABEL = 'Copy for your agent';
/** A few of the rules, by id, named as the rules file names them (detector/antipatterns.json). */
const CHIPS = ['gradient-text', 'side-tab', 'ai-color-palette', 'low-contrast', 'cramped-padding'];
const CANT_SCAN = 'Impeccable can’t read this page.';
const LOADING = 'The page is still loading.';

let overlaysVisible = true;
let activeTabId = null;
/** The front tab's address as last heard, to tell a move of its #fragment (a section spy as the page scrolls) from a navigation. */
let tabUrl = '';
/** Whether two addresses are the same document: the same but for the #fragment. */
const samePage = (a, b) => typeof a === 'string' && typeof b === 'string' && a.split('#')[0] === b.split('#')[0];
let currentScan = null;
let revision = 0;
/** The findings shown (a scan's partial results too), a scan under way, and why this page can't be scanned. */
let shownFindings = [];
let scanning = false;
let blocked = null;
let failed = false;
/** The last scan failed on a page past the capture's caps: no Scan again, which can't succeed there. */
let tooBig = false;
/**
 * The page Scan was pressed on, `{ id, url }`, until its scan starts: at once, or once the page has loaded, so that one
 * press is one scan. Another tab or another page in front before then, and the press is forgotten.
 */
let pressed = null;
const pressedHere = () => pressed?.id === activeTabId && samePage(pressed.url, tabUrl);
/** The settings as saved (defaults as background/service-worker.js `getSettings` has them), and each rule's name by id. */
const DEFAULTS = { disabledRules: [], lineLengthMode: 'strict', spotlightBlur: true };
let settings = DEFAULTS;
let ruleNames = new Map();

async function getActiveTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

/** Pages no extension may scan: the browser's own, and the extension stores. */
function cantScan(url) {
  if (!url) return false;
  if (!/^(https?|file):/.test(url)) return true;
  try {
    const { host, pathname } = new URL(url);
    return host === 'chromewebstore.google.com' || (host === 'chrome.google.com' && pathname.startsWith('/webstore')) || host === 'addons.mozilla.org' || host === 'microsoftedge.microsoft.com';
  } catch { return false; }
}
const whyNot = (tab) => (cantScan(tab?.url) ? CANT_SCAN : tab?.status === 'loading' ? LOADING : null);

/**
 * Chrome says once that a page has loaded. A frame the page adds after that has its tab `loading` again, and no event
 * says when that ends: a tab found loading is looked at again each second until it isn't.
 */
let lookAgain = null;
function show() {
  clearTimeout(lookAgain);
  if (blocked === LOADING) lookAgain = setTimeout(loadState, 1000);
  const count = shownFindings.reduce((sum, item) => sum + item.findings.length, 0);
  const shown = blocked === LOADING ? 'loading' : blocked ? 'blocked' : tooBig ? 'too-big' : failed ? 'failed' : count > 0 ? 'found' : scanning ? 'scanning' : currentScan ? 'clean' : 'rest';
  root.dataset.state = shown;
  btnScan.setAttribute('aria-busy', scanning ? 'true' : 'false');
  scanLabel.textContent = scanning && count === 0 ? 'Scanning' : shown === 'rest' ? 'Scan this page' : 'Scan again';
}

let copiedTimer = null;
/** `copied`: the button says so for a moment; `message`: what went wrong, on the line. */
function showCopyStatus(message, copied = false) {
  clearTimeout(copiedTimer);
  copyLabel.textContent = copied ? 'Copied' : COPY_LABEL;
  if (copied) copiedTimer = setTimeout(() => { copyLabel.textContent = COPY_LABEL; }, 1500);
  if (message || scanError.dataset.from === 'copy') showLine(message, 'copy');
}

function showLine(message, from = 'scan') {
  // Written only when it changes: a screen reader reads the line out each time it is written.
  if (scanError.textContent !== (message || '')) scanError.textContent = message || '';
  scanError.dataset.from = message ? from : '';
}

function showOverlays(visible) {
  overlaysVisible = visible;
  toggleLabel.textContent = overlaysVisible ? 'Hide outlines' : 'Show outlines';
}

/** Outlines an element on the page (null: none), and brings one into view. */
let hovering = false;
const hover = (selector) => {
  if (activeTabId == null || (!selector && !hovering)) return;
  hovering = !!selector;
  Promise.resolve(chrome.runtime.sendMessage(selector ? { action: 'highlight', tabId: activeTabId, selector } : { action: 'unhighlight', tabId: activeTabId })).catch(() => {});
};
const reveal = (selector) => {
  if (activeTabId != null) Promise.resolve(chrome.runtime.sendMessage({ action: 'reveal', tabId: activeTabId, selector })).catch(() => {});
};

const muteRule = (id) => changeSettings(({ disabledRules }) => ({ disabledRules: [...new Set([...disabledRules, id])] }));

function updateFindings(findings) {
  shownFindings = findings;
  const count = findings.reduce((sum, item) => sum + item.findings.length, 0);
  countNumber.textContent = String(count);
  countDisplay.classList.toggle('has-findings', count > 0);
  countLabel.textContent = count === 1 ? 'issue' : 'issues';
  btnToggle.disabled = count === 0;
  // Findings about the whole page alone: nothing is outlined, so there is nothing to hide.
  btnToggle.hidden = count > 0 && findings.every((item) => item.isPageLevel === true);
  ImpeccableFindingsList.render(findingsList, findings, { onHover: hover, onReveal: reveal, onMute: muteRule });
  show();
}

function clearScan() {
  revision++;
  currentScan = null;
  scanning = false;
  failed = false;
  tooBig = false;
  btnCopyAll.disabled = true;
  showCopyStatus('');
  updateFindings([]);
}

function updateFromState(state) {
  if (!state) return;
  revision++;
  currentScan = state.scanComplete && state.url
    ? { findings: state.findings || [], url: state.url, tabId: activeTabId }
    : null;
  scanning = !currentScan && state.scanning === true;
  failed = !!state.scanError;
  tooBig = failed && state.scanTooBig === true;
  btnCopyAll.disabled = !currentScan;
  showCopyStatus('');
  btnScan.disabled = false;
  showLine(blocked || state.scanError);
  showOverlays(state.overlaysVisible !== false);
  updateFindings(state.findings || []);
}

/** A fresh start on the tab in front: nothing scanned, and why it can't be, if it can't. If Scan was pressed on it, it scans. */
function rest(tab) {
  clearScan();
  blocked = whyNot(tab);
  showLine(blocked);
  btnScan.disabled = false;
  if (!pressedHere()) pressed = null;
  scanning = pressed !== null && !blocked;
  if (blocked !== LOADING) pressed = null;
  show();
  if (scanning) chrome.runtime.sendMessage({ action: 'scan', tabId: activeTabId });
}

async function loadState() {
  const requestedAt = revision;
  const tab = await getActiveTab();
  // A scan or navigation broadcast may arrive before this answer, and before the worker's.
  if (!tab || requestedAt !== revision) return;
  activeTabId = tab.id;
  tabUrl = tab.url ?? '';
  if (pressedHere()) { rest(tab); return; }
  pressed = null;
  blocked = whyNot(tab);
  // At once: the worker may have to wake before it answers, and the last tab's `blocked` is still drawn.
  showLine(blocked);
  show();
  chrome.runtime.sendMessage({ action: 'get-state', tabId: tab.id }, state => {
    if (requestedAt !== revision) return;
    // Overlay visibility belongs to the tab, independent of scan validity.
    const validScan = tab.status !== 'loading' && samePage(state?.url, tab.url);
    updateFromState({ ...state, ...(!validScan && { findings: [], scanComplete: false }) });
  });
}

chrome.runtime.onMessage.addListener((msg) => {
  // Unscoped messages and background tabs cannot supply this popup's report.
  if (activeTabId == null || msg.tabId !== activeTabId) return;
  if (msg.action === 'findings-updated') {
    blocked = pressed = null;
    updateFromState({ ...msg, overlaysVisible, scanning: msg.scanComplete !== true });
    btnScan.disabled = false;
    showLine('');
  }
  if (msg.action === 'scan-started') {
    clearScan();
    blocked = pressed = null;
    scanning = true;
    showLine('');
    btnScan.disabled = false;
    show();
  }
  // The page has loaded: only its address can be in the way now.
  if (msg.action === 'navigated') rest({ url: tabUrl });
  if (msg.action === 'scan-failed') {
    clearScan();
    failed = true;
    tooBig = msg.tooBig === true;
    btnScan.disabled = false;
    showLine(msg.message || 'Couldn’t scan this page.');
    show();
  }
  // The cursor back on the page (a fast exit the list never heard): the outline comes off.
  if (msg.action === 'page-pointer-active') hover(null);
  if (msg.action === 'overlays-toggled-broadcast') {
    showOverlays(msg.visible);
  }
});

// Clear at the start of navigation, including a reload with the same URL; once loaded, the page can be scanned.
// `tab` is the tab as it was at the event: asked for afterwards, a page just loaded can be `loading` again (`lookAgain`).
chrome.tabs.onUpdated.addListener((tabId, change, tab) => {
  if (tabId !== activeTabId) return;
  // Only the #fragment moved (a page that marks its section in the address as it scrolls): the same page, its scan stands.
  // Chrome sends it with a status, as it does a load.
  const within = change.url && change.url !== tabUrl && samePage(change.url, tabUrl);
  if (change.url) tabUrl = change.url;
  const left = !within && (change.status === 'loading' || change.url);
  const loaded = change.status === 'complete' && (blocked || (!currentScan && !scanning && !failed));
  if (left || loaded) rest(tab);
});

// The side panel stays open as the person moves from tab to tab (walks/panel/panel.html): it shows the front tab's scan.
chrome.tabs.onActivated?.addListener(() => {
  activeTabId = pressed = null;
  clearScan();
  showLine('');
  btnScan.disabled = false;
  void loadState();
});

btnScan.addEventListener('click', async () => {
  // Pressed, and the tab in front not known yet: Slop check already shows this as scanning (walks/panel/panel.js `read`).
  root.dataset.asking = 'yes';
  const tab = await getActiveTab().finally(() => { delete root.dataset.asking; });
  if (!tab) return;
  activeTabId = tab.id;
  tabUrl = tab.url ?? '';
  pressed = { id: tab.id, url: tabUrl };
  rest(tab);
});

btnCopyAll.addEventListener('click', async () => {
  const scan = currentScan;
  if (!scan || btnCopyAll.disabled) return;
  btnCopyAll.disabled = true;
  showCopyStatus('');
  try {
    const tab = await getActiveTab();
    if (scan !== currentScan) return;
    if (!tab || tab.id !== scan.tabId || !samePage(tab.url, scan.url) || tab.status === 'loading') {
      clearScan();
      showCopyStatus('Page changed. Scan this page before copying.');
      return;
    }
    await navigator.clipboard.writeText(ImpeccableReport.formatFindingsForCopy(scan.findings, scan.url));
    if (scan === currentScan) showCopyStatus('', true);
  } catch {
    if (scan === currentScan) showCopyStatus('Couldn’t copy findings. Try again.');
  } finally {
    if (scan === currentScan) btnCopyAll.disabled = false;
  }
});

btnToggle.addEventListener('click', async () => {
  const tab = await getActiveTab();
  if (!tab) return;
  chrome.runtime.sendMessage({ action: 'toggle-overlays', tabId: tab.id });
  showOverlays(!overlaysVisible);
});

// Leaving the list takes the outline off the page.
findingsList.addEventListener('pointerleave', () => hover(null));
// So does the popup or the panel closing, whatever had focus (a focused finding outlines its element).
window.addEventListener?.('pagehide', () => hover(null));

function showSettings() {
  const lax = settings.lineLengthMode === 'lax';
  // One tab stop for the pair, on the one chosen, as radio buttons have.
  line80.setAttribute('aria-checked', String(!lax));
  line80.setAttribute('tabindex', lax ? '-1' : '0');
  line120.setAttribute('aria-checked', String(lax));
  line120.setAttribute('tabindex', lax ? '0' : '-1');
  blurSwitch.setAttribute('aria-checked', String(settings.spotlightBlur !== false));
  rulesOff.hidden = settings.disabledRules.length === 0;
  rulesOffList.replaceChildren(...settings.disabledRules.map((id) => {
    const row = document.createElement('li');
    const name = document.createElement('span');
    name.textContent = ruleNames.get(id) || id;
    const on = document.createElement('button');
    on.setAttribute('type', 'button');
    on.className = 'off-on';
    on.textContent = 'Turn on';
    on.addEventListener('click', () => changeSettings(({ disabledRules }) => ({ disabledRules: disabledRules.filter((other) => other !== id) })));
    row.append(name, on);
    return row;
  }));
}

/**
 * Saves what `change` makes of the saved settings, then the tab shown (and every other scanned tab) scans again with
 * them. Changes save one after another, so a quick second one reads what the first saved.
 */
let saving = Promise.resolve();
function changeSettings(change) {
  const tabId = activeTabId;
  saving = saving.then(async () => {
    try {
      const saved = await chrome.storage.sync.get(DEFAULTS);
      const update = change(saved);
      await chrome.storage.sync.set(update);
      settings = { ...saved, ...update };
    } catch { return; }
    showSettings();
    const message = tabId == null ? { action: 'disabled-rules-changed' } : { action: 'disabled-rules-changed', tabId };
    Promise.resolve(chrome.runtime.sendMessage(message)).catch(() => {});
  });
  return saving;
}

async function loadSettings() {
  try { settings = await chrome.storage.sync.get(DEFAULTS); } catch { /* the defaults */ }
  showSettings();
}

btnSettings.addEventListener('click', () => {
  prefs.hidden = !prefs.hidden;
  btnSettings.setAttribute('aria-expanded', String(!prefs.hidden));
  if (!prefs.hidden) prefs.scrollIntoView?.({ block: 'nearest' });
});
line80.addEventListener('click', () => changeSettings(() => ({ lineLengthMode: 'strict' })));
line120.addEventListener('click', () => changeSettings(() => ({ lineLengthMode: 'lax' })));
// The arrow keys move between 80 and 120 and choose, as in any radio group.
for (const [from, to, mode] of [[line80, line120, 'lax'], [line120, line80, 'strict']]) {
  from.addEventListener('keydown', (event) => {
    if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    to.focus();
    return changeSettings(() => ({ lineLengthMode: mode }));
  });
}
blurSwitch.addEventListener('click', () => changeSettings(({ spotlightBlur }) => ({ spotlightBlur: !spotlightBlur })));

/** The rules the detector checks, from its own file: a few by name, and how many more. Left empty if it won't load. */
async function loadRules() {
  try {
    const rules = await (await fetch(chrome.runtime.getURL('detector/antipatterns.json'))).json();
    if (!Array.isArray(rules)) return;
    ruleNames = new Map(rules.map((rule) => [rule.id, rule.name]));
    showSettings();
    const names = CHIPS.map((id) => rules.find((rule) => rule.id === id)?.name).filter(Boolean);
    const chips = names.map((name) => { const chip = document.createElement('li'); chip.textContent = name; return chip; });
    if (rules.length > names.length) {
      const more = document.createElement('li');
      more.className = 'more';
      more.textContent = `and ${rules.length - names.length} more`;
      chips.push(more);
    }
    ruleChips.replaceChildren(...chips);
  } catch { /* no rules file: the button alone */ }
}

// Firefox's popup alone has this link; in Chrome's panel Report an issue is in the cog. The same address as there
// (walks/panel/panel.js `helpUrl`): a new issue on the public repository, with the extension's version and nothing of
// the person or the page.
document.getElementById('scan-issue')?.setAttribute('href', `https://github.com/pbakaus/impeccable/issues/new?${new URLSearchParams({ body: `Extension version: ${chrome.runtime.getManifest?.()?.version ?? 'unknown'}\n\n` })}`);

prefs.hidden = true;
show();
showSettings();
void loadSettings();
void loadRules();
loadState();
