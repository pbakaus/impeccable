/**
 * Impeccable extension - the detector
 *
 * Firefox's popup and Chrome's side panel (walks/panel/panel.html `#panel-scan`, the same ids) both run this.
 * `#panel-scan`'s `data-state` says what shows:
 *   rest      the headline, Scan this page, and a few of the rules it checks (every open, every time)
 *   scanning  the same, the button working
 *   found     the count, the findings list (shared/findings-list.js; on Slop check, walks/panel/issue-cards.js), Copy for your agent, Hide outlines, Settings
 *   clean     nothing found, in one line, Scan again, and Settings
 *   loading   the page is still loading: one line saying so
 *   blocked   no extension can read this page (a browser page, the Web Store): Open a web page
 *   too-big   the page is past the capture's caps: one line saying so, as `loading` has it
 *   failed    the scan failed: one line why, and Scan again
 * While Slop check is open in the side panel (`data-auto`, set by walks/panel/panel.js) there is no `rest`: a page with no
 * scan yet is scanned by itself, once it has loaded, and shows `scanning` until then. Scan again says Rescan there,
 * and Copy for your agent says Copy all issues.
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
/** The window this is in, known from its tab: its pages' outlines go when Slop check does (`outlines`). */
let windowId = null;
/** The front tab's address as last heard, to tell a move of its #fragment (a section spy as the page scrolls) from a navigation. */
let tabUrl = '';
/** Whether two addresses are the same page: the same but for a section's #fragment. */
const samePage = (a, b) => typeof a === 'string' && typeof b === 'string' && ImpeccableReport.pageOf(a) === ImpeccableReport.pageOf(b);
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
/** Slop check is open: every page it comes to is scanned as if Scan were pressed on it. Such a press goes when it closes. */
const auto = () => root.dataset.auto === 'yes';
/**
 * A page that changes its own address says it has loaded at once, before it has drawn: such a scan waits until this long
 * after the address moved. A little longer than the page's own rescan after Back (content/content-script.js), so the two
 * don't both run.
 */
const SETTLE_MS = 700;
let movedAt = 0;
let settling = null;
/** A scan asked for that the worker hasn't started: whatever it says of this tab meanwhile is about the one before. */
let asked = false;
/** How long a page may load under `scanning` before the line says that it is still loading. */
const LOADING_MS = 10000;
let loadingSince = 0;
function unsettle() {
  clearTimeout(settling);
  settling = null;
}
const pressedHere = () => pressed?.id === activeTabId && samePage(pressed.url, tabUrl);
/** The settings as saved (defaults as background/service-worker.js `getSettings` has them), and each rule's name by id. */
const DEFAULTS = { disabledRules: [], lineLengthMode: 'strict', spotlightBlur: true };
let settings = DEFAULTS;
let ruleNames = new Map();
let ruleSays = new Map();

async function getActiveTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  windowId = tab?.windowId ?? windowId;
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
  if (blocked === LOADING) lookAgain = setTimeout(() => loadState(), 1000);
  loadingSince = blocked === LOADING ? loadingSince || Date.now() : 0;
  const held = auto() && Date.now() - loadingSince < LOADING_MS;
  const count = kept(shownFindings).reduce((sum, item) => sum + item.findings.length, 0);
  const shown = blocked === LOADING ? (held ? 'scanning' : 'loading') : blocked ? 'blocked' : tooBig ? 'too-big' : failed ? 'failed' : count > 0 ? 'found' : scanning ? 'scanning' : currentScan ? 'clean' : auto() ? 'scanning' : 'rest';
  root.dataset.state = shown;
  btnScan.setAttribute('aria-busy', scanning || shown === 'scanning' ? 'true' : 'false');
  scanLabel.textContent = shown === 'scanning' || (scanning && count === 0) ? 'Scanning' : shown === 'rest' ? 'Scan this page' : auto() ? 'Rescan' : 'Scan again';
  if (!copiedTimer) copyLabel.textContent = copyName();
}

let copiedTimer = null;
const copyName = () => auto() ? 'Copy all issues' : COPY_LABEL;
/** `copied`: the button says so for a moment; `message`: what went wrong, on the line. */
function showCopyStatus(message, copied = false) {
  clearTimeout(copiedTimer);
  copiedTimer = copied ? setTimeout(() => showCopyStatus(''), 1500) : null;
  copyLabel.textContent = copied ? 'Copied' : copyName();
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

/** Slop check opened or left: the outlines on the window's scanned pages come back, or go (background/service-worker.js). */
function outlines(visible) {
  if (visible) showOverlays(true);
  if (windowId !== null) Promise.resolve(chrome.runtime.sendMessage({ action: 'outlines', windowId, tabId: activeTabId, visible })).catch(() => {});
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

/**
 * Slop check's cards (walks/panel/issue-cards.js, Chrome's side panel alone), in the list's place while it is open. One
 * turns a rule off without a new scan: its card stands, off, with Undo, until the next one. Until then that rule's
 * findings are still here, left out of the count and of what is copied.
 */
const cards = () => (auto() ? globalThis.ImpeccableIssueCards : undefined);
const withoutOff = (findings) => (cards() ? pick(findings, (_, { type }) => !settings.disabledRules.includes(type)) : findings);
/**
 * The findings taken off the cards' list (issue-cards.js `removed`, its words from walks/panel/panel.js), kept for the page:
 * left out of the count, the list, what is copied, the toolbar's number and the page's outlines, whole-page ones too. A
 * finding is the same one while its rule and its place are, whatever it measures now; the whole page's while its words are,
 * whatever their numbers.
 */
const removed = globalThis.ImpeccableIssueCards?.removed;
const scanned = () => currentScan?.url ?? tabUrl;
const marksOf = ({ selector, place, detail, isPageLevel }, type) => {
  if (isPageLevel !== true) return { id: [type, selector], place: place && [type, place] };
  return { id: [type, '', String(detail ?? '').replace(/ \(and \d+ more\)/, '').replace(/(?<![\w#])\d+(\.\d+)?/g, '0')] }; // an h2 is not a number
};
const isRemoved = (item, { type, detail }) => !!cards() && removed?.has('slop', scanned(), marksOf({ ...item, detail }, type)) === true;
const pick = (findings, which) => findings.map((item) => ({ ...item, findings: item.findings.filter((finding) => which(item, finding)) })).filter((item) => item.findings.length);
const kept = (findings) => (cards() ? pick(findings, (item, finding) => !isRemoved(item, finding)) : findings);
async function takeOff(found, back = false) {
  await removed.set('slop', scanned(), found, back);
  updateFindings(shownFindings);
}
let removedLine = null;
/** Under the list, or under Nothing left to fix: how many were taken off, and Put back. */
function showRemoved(away) {
  const n = away.reduce((sum, item) => sum + item.findings.length, 0);
  if (String(n) !== (removedLine?.dataset.n ?? '0')) {
    removedLine?.remove();
    removedLine = n ? removed.line(n, removed.words, async () => {
      const gone = pick(shownFindings, isRemoved); // a rescan may have changed which, at the same number
      if (!gone.length) return;
      const [{ isPageLevel, findings: [{ type }] }] = gone;
      await takeOff(gone.flatMap((item) => item.findings.map((finding) => marksOf({ ...item, detail: finding.detail }, finding.type))), true);
      cards()?.focus(isPageLevel ? `page:${type}` : type);
    }) : null;
    if (removedLine) { removedLine.dataset.n = String(n); findingsList.after(removedLine); }
  }
  const clean = root.querySelector?.('.scan-clean');
  if (!clean || !removed?.left) return;
  cleanWords ??= clean.textContent;
  const words = n ? removed.left : cleanWords;
  if (clean.textContent !== words) clean.textContent = words;
}
let cleanWords;
const cardActions = {
  get remove() {
    return removed?.words && { words: removed.words, run: (items, type) => takeOff(items.map((item) => marksOf(item, type))), rest: () => removedLine?.querySelector('button') };
  },
  onLight(selector, as) {
    if (activeTabId != null) Promise.resolve(chrome.runtime.sendMessage(selector ? { action: 'highlight', tabId: activeTabId, selector, as } : { action: 'unhighlight', tabId: activeTabId })).catch(() => {});
  },
  async onCopy(rule, wholePage) {
    const found = pick(kept(shownFindings), (item, { type }) => type === rule && (item.isPageLevel === true) === wholePage);
    try {
      await navigator.clipboard.writeText(ImpeccableReport.formatFindingsForCopy(found, currentScan?.url ?? tabUrl));
      showCopyStatus('');
      return true;
    } catch {
      showCopyStatus('Couldn’t copy findings. Try again.');
      return false;
    }
  },
  onRule(id, off) {
    const change = ({ disabledRules }) => ({ disabledRules: off ? [...new Set([...disabledRules, id])] : disabledRules.filter((other) => other !== id) });
    settings = { ...settings, ...change(settings) };
    showSettings();
    updateFindings(shownFindings);
    void changeSettings(change, { rescan: false });
  },
  describe: (id) => ruleSays.get(id),
};
/** The page scanned has its cards open, and which findings have no outline there: those removed, and those of a rule turned off since the scan. A finding pointed at there opens its card here (`page-pointed`, content/content-script.js). */
function tellPage(findings) {
  if (!cards() || activeTabId == null || !findings.length) return;
  const off = (item, finding) => settings.disabledRules.includes(finding.type) || isRemoved(item, finding);
  Promise.resolve(chrome.runtime.sendMessage({ action: 'slop-cards', tabId: activeTabId, without: pick(findings, off).flatMap(({ selector, findings: its }) => its.map(({ type, detail }) => [selector, type, detail])) })).catch(() => {});
}
/** Which list the findings are drawn in now: the cards are put away whole, as they let go of the page. */
let carded = false;
function drawFindings(findings) {
  if (cards()) {
    carded = true;
    cards().render(findingsList, findings, settings.disabledRules, cardActions);
    showRulesOff();
    return;
  }
  if (carded) globalThis.ImpeccableIssueCards.render(findingsList, [], [], cardActions);
  carded = false;
  ImpeccableFindingsList.render(findingsList, findings, { onHover: hover, onReveal: reveal, onMute: muteRule });
}

const muteRule = (id) => changeSettings(({ disabledRules }) => ({ disabledRules: [...new Set([...disabledRules, id])] }));

function updateFindings(all) {
  shownFindings = all;
  const findings = kept(all);
  const count = withoutOff(findings).reduce((sum, item) => sum + item.findings.length, 0);
  countNumber.textContent = String(count);
  countDisplay.classList.toggle('has-findings', count > 0);
  countLabel.textContent = count === 1 ? 'issue' : 'issues';
  btnToggle.disabled = count === 0;
  // Slop check with every rule found turned off, or every finding removed: nothing is left to copy.
  btnCopyAll.hidden = !!cards() && count === 0;
  // Findings about the whole page alone, or of rules turned off: nothing is outlined, so there is nothing to hide.
  btnToggle.hidden = findings.length > 0 && withoutOff(findings).every((item) => item.isPageLevel === true);
  drawFindings(findings);
  showRemoved(cards() ? pick(all, isRemoved) : []);
  tellPage(all);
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

/** A fresh start on the tab in front: nothing scanned, and why it can't be, if it can't. If Scan was pressed on it, or Slop check is open, it scans. */
function rest(tab) {
  unsettle();
  asked = false;
  if (auto()) pressed = { id: activeTabId, url: tabUrl, auto: true };
  else if (pressed?.auto) pressed = null;
  clearScan();
  blocked = whyNot(tab);
  showLine(blocked);
  btnScan.disabled = false;
  if (!pressedHere()) pressed = null;
  scanning = pressed !== null && !blocked;
  const wait = scanning && pressed.auto ? movedAt + SETTLE_MS - Date.now() : 0;
  if (wait > 0) settling = setTimeout(() => rest({ url: tabUrl }), wait);
  else if (blocked !== LOADING) pressed = null;
  show();
  if (!scanning || settling) return;
  asked = true;
  chrome.runtime.sendMessage({ action: 'scan', tabId: activeTabId });
}

/** The front tab (`known`, when an event brought it) as the worker has it. */
async function loadState(known) {
  const requestedAt = revision;
  const tab = known ?? await getActiveTab();
  // A scan or navigation broadcast may arrive before this answer, and before the worker's. A press of Scan decides for itself.
  if (!tab || requestedAt !== revision || root.dataset.asking) return;
  activeTabId = tab.id;
  tabUrl = tab.url ?? '';
  if (pressedHere()) { rest(tab); return; }
  pressed = null;
  blocked = whyNot(tab);
  // At once: the worker may have to wake before it answers, and the last tab's `blocked` is still drawn.
  showLine(blocked);
  show();
  chrome.runtime.sendMessage({ action: 'get-state', tabId: tab.id }, state => {
    if (requestedAt !== revision || root.dataset.asking) return;
    // Overlay visibility belongs to the tab, independent of scan validity.
    const validScan = tab.status !== 'loading' && samePage(state?.url, tab.url);
    // Slop check, on a page with no scan, none under way and none that failed: it scans. One still loading is looked at again.
    if (auto() && !state?.scanning && !state?.scanError && !(validScan && (state.scanComplete || state.findings?.length))) {
      if (!blocked) rest(tab);
      return;
    }
    updateFromState({ ...state, ...(!validScan && { findings: [], scanComplete: false }) });
  });
}

chrome.runtime.onMessage.addListener((msg, sender) => {
  if (msg.action === 'page-pointed' && activeTabId != null && sender?.tab?.id === activeTabId) cards()?.reveal(msg.type, (item) => item.selector === msg.selector && item.detail === msg.detail);
  // Unscoped messages and background tabs cannot supply this popup's report.
  if (activeTabId == null || msg.tabId !== activeTabId) return;
  if (msg.action === 'findings-updated') {
    // The page before's, late: this one's scan is still to start.
    if (auto() && (pressed || asked)) return;
    blocked = pressed = null;
    updateFromState({ ...msg, overlaysVisible, scanning: msg.scanComplete !== true });
    btnScan.disabled = false;
    showLine('');
  }
  if (msg.action === 'scan-started') {
    unsettle();
    asked = false;
    clearScan();
    blocked = pressed = null;
    scanning = true;
    showLine('');
    btnScan.disabled = false;
    show();
  }
  // The page has loaded: only its address can be in the way now. The worker drops the scans it had, not one it has yet to start.
  if (msg.action === 'navigated') showOverlays(true); // a new page's outlines start shown
  if (msg.action === 'navigated' && !(auto() && asked)) rest({ url: tabUrl });
  if (msg.action === 'scan-failed') {
    if (auto() && (pressed || asked)) return;
    clearScan();
    failed = true;
    tooBig = msg.tooBig === true;
    btnScan.disabled = false;
    showLine(msg.message || 'Couldn’t scan this page.');
    show();
  }
  // The cursor back on the page (a fast exit the list never heard): the outline comes off.
  // A press there lets go of what Show selected too (the page has already).
  if (msg.action === 'page-pointer-active') { hover(null); if (msg.pressed) cards()?.letGo(true); else cards()?.leave(true); }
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
  if (left) movedAt = Date.now();
  // Slop check on a tab that was only found loading: the worker may have its results.
  if (loaded && !left && auto() && !pressed) void loadState(tab);
  else if (left || loaded) rest(tab);
});

// The side panel stays open as the person moves from tab to tab (walks/panel/panel.html): it shows the front tab's scan.
chrome.tabs.onActivated?.addListener(() => {
  cards()?.letGo(); // while the tab left is still the one it speaks to
  activeTabId = pressed = null;
  asked = false;
  movedAt = 0;
  unsettle();
  clearScan();
  showLine('');
  btnScan.disabled = false;
  void loadState();
});

btnScan.addEventListener('click', async () => {
  // Pressed, and the tab in front not known yet: Slop check already shows this as scanning (walks/panel/panel.js `read`).
  root.dataset.asking = 'yes';
  const from = auto();
  const tab = await getActiveTab().finally(() => { delete root.dataset.asking; });
  // Slop check was left meanwhile: nothing scans outside it.
  if (!tab || (from && !auto())) return;
  activeTabId = tab.id;
  tabUrl = tab.url ?? '';
  pressed = { id: tab.id, url: tabUrl };
  rest(tab);
});

// Slop check opened or left (walks/panel/panel.js): what it would have scanned by itself goes with it.
root.addEventListener('auto', () => {
  outlines(auto());
  updateFindings(shownFindings); // in the list that goes with the screen
  if (auto()) void loadState();
  else if (pressed?.auto) {
    pressed = null;
    if (settling) scanning = false;
    unsettle();
  }
  show();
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
      if (auto()) void loadState();
      else showCopyStatus('Page changed. Scan this page before copying.');
      return;
    }
    await navigator.clipboard.writeText(ImpeccableReport.formatFindingsForCopy(withoutOff(kept(scan.findings)), scan.url));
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
window.addEventListener?.('pagehide', () => { hover(null); if (auto()) outlines(false); });

function showSettings() {
  const lax = settings.lineLengthMode === 'lax';
  // One tab stop for the pair, on the one chosen, as radio buttons have.
  line80.setAttribute('aria-checked', String(!lax));
  line80.setAttribute('tabindex', lax ? '-1' : '0');
  line120.setAttribute('aria-checked', String(lax));
  line120.setAttribute('tabindex', lax ? '0' : '-1');
  blurSwitch.setAttribute('aria-checked', String(settings.spotlightBlur !== false));
  showRulesOff();
}

/** The rules turned off, each with Turn on. On Slop check a card still standing as off says so itself, until the next scan. */
let rulesOffShown = null;
function showRulesOff() {
  const standing = new Set(cards() ? kept(shownFindings).flatMap((item) => item.findings.map(({ type }) => type)) : []);
  const away = settings.disabledRules.filter((id) => !standing.has(id));
  const shown = JSON.stringify(away.map((id) => ruleNames.get(id) || id));
  if (shown === rulesOffShown) return; // redrawn as results arrive: one with the focus keeps it
  rulesOffShown = shown;
  rulesOff.hidden = away.length === 0;
  rulesOffList.replaceChildren(...away.map((id) => {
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
 * them (`rescan: false`: at the next scan). Changes save one after another, so a quick second one reads what the first saved.
 */
let saving = Promise.resolve();
function changeSettings(change, { rescan = true } = {}) {
  const tabId = activeTabId;
  saving = saving.then(async () => {
    try {
      const saved = await chrome.storage.sync.get(DEFAULTS);
      const update = change(saved);
      await chrome.storage.sync.set(update);
      settings = { ...saved, ...update };
    } catch {
      if (!rescan) { await loadSettings(); updateFindings(shownFindings); } // shown before it was saved
      return;
    }
    showSettings();
    if (!rescan) return;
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
    ruleSays = new Map(rules.map((rule) => [rule.id, rule.description]));
    if (cards()) drawFindings(kept(shownFindings));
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
// Findings can be here before the rules turned off and the findings removed are known.
for (const known of [loadSettings(), removed?.load?.()]) void known?.then(() => { if (cards() && shownFindings.length) updateFindings(shownFindings); });
void loadRules();
loadState();
