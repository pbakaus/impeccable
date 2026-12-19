/**
 * Impeccable extension - Service Worker
 *
 * Routes messages between the detector (Chrome's side panel, Firefox's popup:
 * popup/popup.js) and content scripts. Maintains per-tab state and updates the
 * badge. Also owns the offscreen document that hosts the WebAssembly rule core
 * (a background-page iframe in Firefox): the content script measures the page
 * (a snapshot), that document runs the rules over it, and the content script
 * draws the result. The detector sees none of that, only its messages.
 */

// Per-tab state: { tabId: { findings, overlaysVisible, injected } }
const tabState = new Map();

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

let askBadge = null;

function paintAskBadge(tabId) {
  chrome.action.setBadgeText({ text: askBadge.text, tabId }).catch(() => {});
  chrome.action.setBadgeBackgroundColor({ color: askBadge.color, tabId }).catch(() => {});
  if (typeof chrome.action.setBadgeTextColor === 'function') {
    const pending = chrome.action.setBadgeTextColor({ color: askBadge.textColor, tabId });
    if (pending && typeof pending.catch === 'function') pending.catch(() => {});
  }
}

function updateBadge(tabId) {
  const state = tabState.get(tabId);
  // A pick's check (REN-3145) scans the page again under the person's eyes: the badge waits for its end.
  if (state?.quietBadge) {
    if (askBadge) paintAskBadge(tabId);
    return;
  }
  if (state) state.badgeWritten = true;
  if (askBadge) {
    paintAskBadge(tabId);
    return;
  }
  // Count total anti-pattern findings (an element may carry several), matching
  // the detector's count rather than the flagged-element count.
  // Without those taken off Slop check's list.
  const count = (state?.findings?.reduce((sum, f) => sum + (f.findings?.length || 0), 0) || 0) - (state?.removed || 0);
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

// Lets walks/toolbar.js give a waiting Yes/No question priority over per-tab scan badges and restore them afterward
// without coupling service-worker.js (which also runs standalone in Firefox) to walks/. Tabs created only by
// get-state after a worker restart have badgeWritten = false so stale-badge cleanup still inspects them.
globalThis.impeccableBadges = {
  setAsk(badge) {
    askBadge = badge || null;
    for (const [id, state] of tabState) {
      if (!state.badgeWritten && !state.quietBadge) continue;
      if (askBadge) paintAskBadge(id);
      else if (state.quietBadge) chrome.action.setBadgeText({ text: '', tabId: id }).catch(() => {});
      else updateBadge(id);
    }
  },
  hasTab(tabId) {
    const state = tabState.get(tabId);
    return Boolean(state?.badgeWritten || state?.quietBadge);
  },
  hasBadgedTab(tabId) {
    return Boolean(tabState.get(tabId)?.badgeWritten);
  },
};

// The detector's Settings write these (popup/popup.js, the same defaults).
async function getSettings() {
  return chrome.storage.sync.get({
    disabledRules: [],
    lineLengthMode: 'strict', // 'strict' = 80, 'lax' = 120
    spotlightBlur: true,      // dim/blur the page on hover-highlight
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
// minimize the always-on footprint; the script is only loaded when the person scans.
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

/** The capture's caps (30,000 elements, 48 MB: browser-bundle/15-snapshot.js), as it words them. */
const TOO_BIG = /^page has more than \d+ elements$|^snapshot is \d+ bytes \(limit \d+\)$/;
const TOO_BIG_LINE = 'This page is too big to scan. Try a smaller page.';

function reportScanFailure(tabId, raw, scanId) {
  const state = tabState.get(tabId);
  if (!scanId || state?.scanId !== scanId) return;
  // A page past the caps can't be scanned again as it is: said in words, with no Scan again (REN-2936).
  const tooBig = TOO_BIG.test(raw);
  const message = tooBig ? TOO_BIG_LINE : raw;
  Object.assign(state, { findings: [], url: '', scanComplete: false, scanning: false, scanError: message, scanTooBig: tooBig });
  updateBadge(tabId);
  chrome.runtime.sendMessage({ action: 'scan-failed', tabId, message, tooBig }).catch(() => {});
}

// The outlines show only while Slop check is open in the side panel (popup/popup.js `outlines`): the windows where it
// was left, whose scanned pages have theirs put away. A scan still on its way when it is left draws hidden.
const putAway = new Set();
/** The tabs whose side panel closed: their outlines alone are put away, until Slop check is open or Scan pressed there again. */
const closedOn = new Set();
async function showOutlines({ windowId, tabId, visible }) {
  if (visible) putAway.delete(windowId); else putAway.add(windowId);
  // The tab in front at once: the panel asks for its state next.
  if (tabState.has(tabId)) getState(tabId).overlaysVisible = visible;
  for (const { id, active } of await chrome.tabs.query({ windowId })) {
    if (visible && active) closedOn.delete(id);
    const now = !putAway.has(windowId) && !closedOn.has(id);
    if (tabState.has(id)) getState(id).overlaysVisible = now;
    // Only a page with the content script answers.
    chrome.tabs.sendMessage(id, { action: 'set-overlays', visible: now }).catch(() => {});
  }
}

/**
 * `byHand`: Scan pressed in the side panel or the popup, which shows the outlines again on the tab. `outlined: false`: a
 * check that draws its own spotlight, so the scan's outlines stay off the page, after it too. `quiet`: the badge waits.
 */
// `unfold`: a pick's check asks the core for every element of each rule (`unfoldRepeats`), never one finding that counts
// the rest ("(and 3 more)"), so what is inside the pick is known, not guessed (Paul, Loop 01a25907).
async function sendScanToTab(tabId, { byHand = false, outlined = true, quiet = false, unfold = false } = {}) {
  const away = new Set(putAway);
  const reopened = byHand && closedOn.delete(tabId);
  const state = getState(tabId);
  const scanId = crypto.randomUUID();
  const isCurrent = () => tabState.get(tabId) === state && state.scanId === scanId;
  Object.assign(state, { scanId, findings: [], url: '', scanComplete: false, scanning: true, scanError: null, quietBadge: quiet, removed: 0 });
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
    const config = { ...(await buildScanConfig()), ...(unfold ? { unfoldRepeats: true } : {}) };
    if (!isCurrent()) return;
    const outlines = outlined && !closedOn.has(tabId) ? {} : { outlines: false };
    if (reopened) outlines.outlines ??= true;
    if (outlines.outlines !== false && (away.size || putAway.size)) {
      const { windowId } = await chrome.tabs.get(tabId);
      if (!isCurrent()) return;
      // Away before the press, not since it.
      if (byHand && away.has(windowId)) { putAway.delete(windowId); outlines.outlines = true; }
      else if (putAway.has(windowId)) outlines.outlines = false;
    }
    await chrome.tabs.sendMessage(tabId, { action: 'scan', config, scanId, ...outlines });
  } catch (err) {
    reportScanFailure(tabId, `Couldn’t start the scan: ${err?.message || err}`, scanId);
  }
}

// Whether a message came from this extension's own popup or side panel, never
// from a tab: Chrome sets `sender.tab` for content scripts.
const fromExtensionPage = (sender) => sender?.id === chrome.runtime.id && !sender.tab && typeof sender.url === 'string'
  && [chrome.runtime.getURL('popup/'), chrome.runtime.getURL('walks/panel/')].some((page) => sender.url.startsWith(page));

// An instrument (`align` or `optical`) on one tab: inject and start the core as a scan does, then the tab measures and
// answers the Measurement. `selector`: inside a pick alone. Leaves the tab's scan alone.
const INSTRUMENTS = ['align', 'optical'];
async function measureTab(tabId, instrument = 'align', selector = '') {
  if (!INSTRUMENTS.includes(instrument)) return { ok: false, why: 'instrument' };
  const { ok, error } = await ensureContentScriptInjected(tabId, getState(tabId).scanId);
  if (!ok) return { ok: false, why: `Couldn’t measure this page${error ? `: ${error}` : '.'}` };
  try {
    await ensureOffscreenDocument();
  } catch (err) {
    return { ok: false, why: `Couldn’t start the rule core: ${err?.message || err}` };
  }
  try {
    const r = await chrome.tabs.sendMessage(tabId, { action: 'measure', instrument, ...(selector ? { selector } : {}) });
    if (!r || r.error) return { ok: false, why: r?.error || 'The page did not answer.' };
    return { ok: true, measurement: r.measurement };
  } catch (err) {
    return { ok: false, why: err?.message || String(err) };
  }
}

// One view of a picture of the tab (`dataUrl`, taken by its caller) drawn by the core: a pixel view from the picture
// alone, a layout view (guides, boxes, gaps) over a capture the tab parks in the offscreen core under a fresh id.
const LAYOUT_VIEWS = ['guides', 'boxes', 'gaps'];
async function viewTab(tabId, kind, dataUrl) {
  let id = null;
  let at;
  if (LAYOUT_VIEWS.includes(kind)) {
    const { ok, error } = await ensureContentScriptInjected(tabId, getState(tabId).scanId);
    if (!ok) return { ok: false, why: error || 'inject' };
    try {
      await ensureOffscreenDocument();
      id = crypto.randomUUID();
      const r = await chrome.tabs.sendMessage(tabId, { action: 'layout', id });
      if (!r?.ok) return { ok: false, why: r?.error || 'The page did not answer.' };
      at = r.at;
    } catch (err) {
      return { ok: false, why: err?.message || String(err) };
    }
  }
  try {
    await ensureOffscreenDocument();
    const r = await chrome.runtime.sendMessage({ target: 'impeccable-offscreen', action: 'view', kind, dataUrl, id });
    // `at`: where the page's capture was taken, for its caller to hold against its picture.
    return r?.data ? { ok: true, data: r.data, ...(at ? { at } : {}) } : { ok: false, why: r?.error || 'draw' };
  } catch (err) {
    return { ok: false, why: err?.message || String(err) };
  }
}

// What the agent's own looks (walks/agent.js, Chrome only: it can't import this classic script) call directly, never
// through a message any page or panel could send.
globalThis.impeccableLooks = { align: (tabId) => measureTab(tabId, 'align'), measure: measureTab, view: viewTab, check: (...args) => checkTab(...args),
  // The tab's newest check, as a number: read just after starting one, it names that check.
  checkTurn: (tabId) => checkTurns.get(tabId) ?? 0,
  // Live letting go of the pick's check it started: its answer goes stale, and the page's quiet and marks go.
  // A newer check (the side panel's) has taken the page over: it is left alone.
  clearCheck: (tabId, turn) => {
    if (checkTurns.get(tabId) !== turn) return null;
    nextCheckTurn(tabId);
    return alignMarks({ action: 'align-clear', tabId });
  },
  // The side panel closed: a word it sends as it goes can be lost, so Slop check's outlines are put away and its Align
  // check let go of here. A worker started anew since knows of no check, the panel's included, and takes the marks off
  // all the same.
  panelClosed: (tabId) => {
    closedOn.add(tabId);
    if (tabState.has(tabId)) getState(tabId).overlaysVisible = false;
    chrome.tabs.sendMessage(tabId, { action: 'set-overlays', visible: false }).catch(() => {});
    const turn = panelChecks.get(tabId);
    panelChecks.delete(tabId);
    return globalThis.impeccableLooks.clearCheck(tabId, turn);
  } };

// The detector's scan of a tab, to its end: its findings, or why it stopped. A scan another one replaced, a failure, or one
// that runs past DETECTOR_MS (a page far past the capture's caps) is not a result.
const DETECTOR_MS = 60_000;
// `quiet`: the badge holds still until the scan ends, then shows the page's count once.
function scanToEnd(tabId, { quiet = false, unfold = false } = {}) {
  const run = sendScanToTab(tabId, { quiet, outlined: false, unfold });
  const { scanId } = getState(tabId);
  const settled = (answer) => {
    const state = tabState.get(tabId);
    if (quiet && state?.scanId === scanId) { state.quietBadge = false; updateBadge(tabId); }
    return answer;
  };
  return run.then(() => new Promise((resolve) => {
    const started = Date.now();
    const look = () => {
      const state = tabState.get(tabId);
      if (state?.scanId !== scanId) resolve({ ok: false, why: 'replaced' });
      else if (state.scanError) resolve({ ok: false, why: state.scanError });
      // `truncated`: the core stopped listing a rule's elements at its guard, so the list isn't whole.
      else if (state.scanComplete) resolve({ ok: true, findings: state.findings, truncated: state.stats?.truncated === true });
      else if (Date.now() - started > DETECTOR_MS) resolve({ ok: false, why: 'timeout' });
      else setTimeout(look, 150);
    };
    look();
  })).then(settled);
}

// Check (REN-3110): the detector, align and optical on one tab, as one list in page order (content/align-overlay.js puts
// the rows in order, where their elements can be measured, and keeps them for the spotlight). `selector`: a pick alone
// (REN-3145): align and optical measure inside it, and the detector's rules count only its elements in it.
// `{ ok, rows: [{ n, kind, what, fix, where, detail, box }], checked, missed }`: `detail` says why in the finding's own
// words; `box` is where it is in document coordinates (null when it has no place); `missed` names what couldn't run,
// never hidden. A pick's check keeps the page quiet from the start (no outline flashes, the badge holds still), and a
// pick no longer on the page answers `gone`.
// A tab's newest check: a newer check, or a clear of its marks (leaving Check), makes an older one's answer stale, so it
// never puts its rows on the page.
const checkTurns = new Map();
const nextCheckTurn = (tabId) => { const turn = (checkTurns.get(tabId) ?? 0) + 1; checkTurns.set(tabId, turn); return turn; };
/** The side panel's own newest check of each tab, by its turn. */
const panelChecks = new Map();
// `design: false`: alignment and optical alone, without the detector (Align check), with alignment's marks on the page;
// each row then has `miss: { card, name, say }`, what its card says.
async function checkTab(tabId, { selector = '', design = true } = {}) {
  const turn = nextCheckTurn(tabId);
  // One deadline for the whole check: a scan that ran past it leaves the core busy, and align and optical would wait
  // behind it, so what is left of the deadline bounds them too.
  const started = Date.now();
  const bounded = (work) => {
    let timer;
    const late = new Promise((resolve) => { timer = setTimeout(() => resolve({ ok: false, why: 'timeout' }), Math.max(0, started + DETECTOR_MS - Date.now())); });
    return Promise.race([work, late]).finally(() => clearTimeout(timer));
  };
  // A pick's check that ends without rows takes its quiet off the page again, unless a newer check owns the page.
  const fail = async (answer) => {
    if (selector && checkTurns.get(tabId) === turn) await inLane(tabId, () => chrome.tabs.sendMessage(tabId, { action: 'align-clear' }).catch(() => null));
    return answer;
  };
  if (selector) {
    await inLane(tabId, async () => {
      if (checkTurns.get(tabId) !== turn) return null;
      await chrome.scripting.executeScript({ target: { tabId }, files: ['content/align-overlay.js'] });
      return chrome.tabs.sendMessage(tabId, { action: 'check-quiet' });
    });
  }
  const scan = design ? await scanToEnd(tabId, { quiet: !!selector, unfold: !!selector }) : { ok: false };
  const align = await bounded(measureTab(tabId, 'align', selector));
  const optical = await bounded(measureTab(tabId, 'optical', selector));
  // A pick's design check is whole only on a whole list: one the core cut short is said as not checked, never as fine.
  const ran = { ...(design && { design: scan.ok && !(selector && scan.truncated) }), alignment: align.ok, optical: optical.ok };
  const checked = Object.keys(ran).filter((kind) => ran[kind]);
  const missed = Object.keys(ran).filter((kind) => !ran[kind]);
  if (!checked.length) return fail({ ok: false, why: scan.why || align.why || optical.why || 'page', checked, missed });
  const found = { detector: ran.design ? scan.findings : [], align: align.measurement?.findings ?? [], optical: optical.measurement?.findings ?? [] };
  if (checkTurns.get(tabId) !== turn) return { ok: false, why: 'replaced', checked, missed };
  const shown = await inLane(tabId, async () => {
    if (checkTurns.get(tabId) !== turn) return null;
    await chrome.scripting.executeScript({ target: { tabId }, files: design ? ['content/align-overlay.js'] : ['content/select.js', 'content/align-marks.js', 'content/align-overlay.js'] });
    return chrome.tabs.sendMessage(tabId, { action: 'check-show', found, ...(selector ? { scope: selector } : {}), ...(design ? {} : { marked: true }) });
  });
  if (checkTurns.get(tabId) !== turn) return { ok: false, why: 'replaced', checked, missed };
  if (shown?.gone) return fail({ ok: false, why: 'gone', checked: [], missed: Object.keys(ran) });
  if (!Array.isArray(shown?.rows)) return fail({ ok: false, why: 'page', checked, missed });
  return { ok: true, rows: shown.rows.map(({ n, kind, what, fix, where, detail, box, miss }) => ({ n, kind, what, fix, where, detail, box: box ?? null, ...(miss ? { miss } : {}) })), checked, missed };
}

// The Alignment lens's marks on a tab (REN-2750, content/align-overlay.js), asked for by the popup or side panel alone.
// One lane per tab: a tab's show, focus, blur and clear run in the order asked, so a clear never overtakes a show
// still injecting (which would bring the marks back after the lens was left).
// The Views lens's steps share the lane.
const lenses = new Map();
function inLane(tabId, work, most = 3000) {
  // A step holds the lane 3 s at most (a hidden tab, a page that stopped answering), so a clear always gets through.
  const step = () => Promise.race([work(), new Promise((r) => { setTimeout(r, most); })]);
  const next = (lenses.get(tabId) ?? Promise.resolve()).then(step).catch(() => null);
  lenses.set(tabId, next);
  void next.finally(() => { if (lenses.get(tabId) === next) lenses.delete(tabId); });
  return next;
}
const alignMarks = (msg) => inLane(msg.tabId, () => alignStep(msg));
/** The tab, if it is still the one showing in its window: a capture of anything else is never taken or passed on. */
const stillShowing = (tabId) => chrome.tabs.get(tabId).then((tab) => (tab.active ? tab : null), () => null);
async function alignStep(msg) {
  const { tabId, action } = msg;
  if (action === 'align-show') await chrome.scripting.executeScript({ target: { tabId }, files: ['content/align-overlay.js'] });
  if (action !== 'align-focus') return chrome.tabs.sendMessage(tabId, action === 'align-show' ? { action, measurement: msg.measurement } : action === 'align-marks' ? { action, without: msg.without } : { action });
  // The miss in view, then a capture of the tab as it is (its marks on, the dim not yet) for the loupe. Chrome takes
  // two captures a second: past that, the dim alone. `turn` lets the tab drop a focus a blur has overtaken.
  // `as`: Align check's, pointed at (`peek`) or selected (`held`); a row lit already stays as it is (`done`).
  const as = msg.as ? { as: msg.as } : {};
  const at = await chrome.tabs.sendMessage(tabId, { action: 'align-prepare', index: msg.index, ...as });
  if (!at || at.done) return null;
  const tab = await stillShowing(tabId);
  const shot = tab ? await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' }).catch(() => null) : null;
  const dataUrl = shot && (await stillShowing(tabId)) ? shot : null;
  const { turn, ...view } = at;
  return chrome.tabs.sendMessage(tabId, { action, index: msg.index, turn, ...as, capture: dataUrl ? { dataUrl, ...view } : null });
}

// The Views lens (REN-2750): the three pixel views of what the tab shows, drawn by the core in the offscreen document
// from a capture taken with the detector's outlines stepped aside; then one view at a time over the page on a hover.
async function viewsOf(tabId) {
  if (!(await stillShowing(tabId))) return { ok: false, why: 'hidden' };
  try {
    await chrome.scripting.executeScript({ target: { tabId }, files: ['content/views-overlay.js'] });
    const size = await chrome.tabs.sendMessage(tabId, { action: 'views-prepare' });
    const tab = size && (await stillShowing(tabId));
    const dataUrl = tab ? await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' }).catch(() => null) : null;
    await chrome.tabs.sendMessage(tabId, { action: 'views-ready' }).catch(() => undefined);
    if (!dataUrl || !(await stillShowing(tabId))) return { ok: false, why: 'capture' };
    await ensureOffscreenDocument();
    const drawn = await chrome.runtime.sendMessage({ target: 'impeccable-offscreen', action: 'views', dataUrl, width: size.width, height: size.height });
    // `shot`: the capture they are of, which the page shows only while it is still where it was then.
    return drawn?.views ? { ok: true, views: drawn.views, shot: size.shot } : { ok: false, why: 'draw' };
  } catch {
    await chrome.tabs.sendMessage(tabId, { action: 'views-ready' }).catch(() => undefined);
    return { ok: false, why: 'page' };
  }
}
function viewsStep(msg) {
  const { tabId, action } = msg;
  return chrome.tabs.sendMessage(tabId, action === 'views-show' ? { action, dataUrl: msg.dataUrl, shot: msg.shot } : { action });
}

// Heat map (content/heat-overlay.js): `heat-open` puts its scripts in the tab, the side panel holds it there over its own
// port, and each `heat` works out what is on screen now: the page alone captured, then its scores given to the page, which
// draws them only if it is still where it was (`moved` when it isn't: the page says when it rests). `capture`: Chrome takes
// two a second, and the panel asks again.
const HEAT_FILES = ['content/views-overlay.js', 'content/select.js', 'content/heat-overlay.js'];
/** The one place the scores come from: the core's, in the offscreen document. `{ cell, cols, rows, scores }`, or null. */
async function heatScores(dataUrl, { width, height }) {
  await ensureOffscreenDocument();
  const grid = await chrome.runtime.sendMessage({ target: 'impeccable-offscreen', action: 'scores', dataUrl, width, height });
  return grid?.scores ? { cell: grid.cell, cols: grid.cols, rows: grid.rows, scores: grid.scores } : null;
}
async function heatOf(tabId) {
  if (!(await stillShowing(tabId))) return { ok: false, why: 'hidden' };
  try {
    const size = await chrome.tabs.sendMessage(tabId, { action: 'heat-prepare' });
    if (!size) return { ok: false, why: 'page' };
    const tab = await stillShowing(tabId);
    const dataUrl = tab ? await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' }).catch(() => null) : null;
    await chrome.tabs.sendMessage(tabId, { action: 'views-ready' }).catch(() => undefined);
    if (!(await stillShowing(tabId))) return { ok: false, why: 'hidden' };
    if (!dataUrl) return { ok: false, why: 'capture' };
    const grid = await heatScores(dataUrl, size);
    if (!grid) return { ok: false, why: 'draw' };
    const shown = await chrome.tabs.sendMessage(tabId, { action: 'heat-scores', shot: size.shot, grid });
    return shown?.ok ? { ok: true } : { ok: false, why: 'moved' };
  } catch {
    await chrome.tabs.sendMessage(tabId, { action: 'views-ready' }).catch(() => undefined);
    return { ok: false, why: 'page' };
  }
}

// Focus check (content/focus-overlay.js): puts its script in the tab and answers where Notan splits this page's tones.
// The side panel then holds the look on the page itself, over its own port.
async function focusOn(tabId) {
  if (!(await stillShowing(tabId))) return { ok: false, why: 'hidden' };
  try {
    await chrome.scripting.executeScript({ target: { tabId }, files: ['content/select.js', 'content/focus-overlay.js'] });
    const size = await chrome.tabs.sendMessage(tabId, { action: 'focus-prepare' });
    const tab = await stillShowing(tabId);
    const dataUrl = tab ? await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' }).catch(() => null) : null;
    if (!(await stillShowing(tabId))) return { ok: false, why: 'hidden' };
    // No picture (Chrome takes two a second): even thirds.
    return { ok: true, tones: (dataUrl && await tonesOf(dataUrl, size).catch(() => null)) || [85, 170] };
  } catch {
    return { ok: false, why: 'page' };
  }
}
/**
 * The two brightnesses that best split a picture into dark, middle and light: the core's Notan (crates/comp
 * `views::notan`, Otsu's method over the softened picture), read from every other pixel.
 */
async function tonesOf(dataUrl, { width, height }) {
  const shot = await createImageBitmap(await (await fetch(dataUrl)).blob());
  const ctx = new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true });
  ctx.drawImage(shot, 0, 0, width, height);
  shot.close();
  const { data } = ctx.getImageData(0, 0, width, height);
  const gray = new Float32Array(width * height);
  for (let i = 0, p = 0; i < gray.length; i++, p += 4) gray[i] = 0.2126 * data[p] + 0.7152 * data[p + 1] + 0.0722 * data[p + 2];
  const counts = new Float64Array(256);
  let total = 0;
  for (let y = 1; y < height - 1; y += 2) {
    for (let x = 1; x < width - 1; x += 2) {
      let sum = 0;
      for (let at = (y - 1) * width + x; at <= (y + 1) * width + x; at += width) sum += gray[at - 1] + gray[at] + gray[at + 1];
      counts[Math.round(sum / 9)] += 1;
      total += 1;
    }
  }
  // Up to each brightness: the share of the picture, and its sum.
  const share = [];
  const sums = [];
  counts.forEach((n, v) => { share.push((share[v - 1] ?? 0) + n / total); sums.push((sums[v - 1] ?? 0) + v * n / total); });
  const mean = sums[255];
  let best = null;
  let most = -1;
  for (let a = 1; a < 254; a++) {
    if (share[a] < 1e-4) continue;
    const dark = sums[a] / share[a];
    for (let b = a + 1; b < 255; b++) {
      const middles = share[b] - share[a];
      const lights = 1 - share[b];
      if (middles < 1e-4 || lights < 1e-4) continue;
      const middle = (sums[b] - sums[a]) / middles;
      const light = (mean - sums[b]) / lights;
      if (middle - dark < 6 || light - middle < 6) continue;
      const apart = share[a] * (dark - mean) ** 2 + middles * (middle - mean) ** 2 + lights * (light - mean) ** 2;
      if (apart > most) { most = apart; best = [a + 0.5, b + 0.5]; }
    }
  }
  return best;
}

// Chrome MV3 keeps sender.url at the document's initial URL across SPA history.pushState/replaceState navigations,
// whereas sender.tab.url tracks the live address bar. Prefer a same-origin URL captured with the snapshot (so an SPA
// navigation mid-scan never relabels the old page's findings), falling back to sender.tab?.url, then sender.url.
function scanUrlFor(msgUrl, sender) {
  const trusted = sender.tab?.url || sender.url || '';
  if (typeof msgUrl !== 'string' || !msgUrl || !trusted) return trusted;
  try {
    const reported = new URL(msgUrl);
    const actual = new URL(trusted);
    if ((reported.protocol === 'http:' || reported.protocol === 'https:') && reported.origin === actual.origin) {
      return reported.href;
    }
  } catch { /* fall back to browser-supplied URL */ }
  return trusted;
}

// Handle messages from content scripts and popup
chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  // Content script <-> offscreen document traffic (snapshots, facts, results)
  // is addressed to the offscreen document; it answers, this worker stays out.
  if (msg && msg.target === 'impeccable-offscreen') return false;

  if (['align-show', 'align-marks', 'align-focus', 'align-blur', 'align-clear'].includes(msg?.action)) {
    if (!fromExtensionPage(sender) || !Number.isInteger(msg.tabId)) { sendResponse({ ok: false, why: 'origin' }); return false; }
    if (msg.action === 'align-clear') nextCheckTurn(msg.tabId);
    alignMarks(msg).then(() => sendResponse({ ok: true }), () => sendResponse({ ok: false }));
    return true;
  }

  if (msg?.action === 'views' || ['views-show', 'views-hide', 'views-clear'].includes(msg?.action)) {
    if (!fromExtensionPage(sender) || !Number.isInteger(msg.tabId)) { sendResponse({ ok: false, why: 'origin' }); return false; }
    // Drawing the views takes longer than a mark: its lane step may hold 15 s.
    const work = msg.action === 'views' ? inLane(msg.tabId, () => viewsOf(msg.tabId), 15000) : inLane(msg.tabId, () => viewsStep(msg));
    work.then((answer) => sendResponse(msg.action === 'views' ? (answer ?? { ok: false, why: 'slow' }) : { ok: true }), () => sendResponse({ ok: false }));
    return true;
  }

  if (msg?.action === 'heat-open' || msg?.action === 'heat') {
    if (!fromExtensionPage(sender) || !Number.isInteger(msg.tabId)) { sendResponse({ ok: false, why: 'origin' }); return false; }
    if (msg.action === 'heat-open') chrome.scripting.executeScript({ target: { tabId: msg.tabId }, files: HEAT_FILES }).then(() => sendResponse({ ok: true }), () => sendResponse({ ok: false, why: 'page' }));
    else inLane(msg.tabId, () => heatOf(msg.tabId), 15000).then((answer) => sendResponse(answer ?? { ok: false, why: 'slow' }));
    return true;
  }

  if (msg?.action === 'focus') {
    if (!fromExtensionPage(sender) || !Number.isInteger(msg.tabId)) { sendResponse({ ok: false, why: 'origin' }); return false; }
    inLane(msg.tabId, () => focusOn(msg.tabId), 15000).then((answer) => sendResponse(answer ?? { ok: false, why: 'slow' }));
    return true;
  }

  const tabId = msg.tabId || sender.tab?.id;

  if (msg.action === 'findings' && tabId) {
    void acceptScanMessage(tabId, msg.scanId, (state) => {
      state.findings = msg.findings || [];
      state.url = scanUrlFor(msg.url, sender);
      state.scanComplete = msg.scanComplete === true;
      state.scanning = !state.scanComplete;
      state.scanError = null;
      state.injected = true;
      if (msg.stats) state.stats = msg.stats;
      updateBadge(tabId);
      // Broadcast for the detector
      chrome.runtime.sendMessage({ action: 'findings-updated', tabId, findings: state.findings, url: state.url, scanComplete: state.scanComplete }).catch(() => {});
    }).then(() => sendResponse({ ok: true }));
  }

  else if (msg.action === 'prepare-rule-core' && tabId) {
    prepareRuleCore(tabId, msg.scanId).then(sendResponse, err => {
      sendResponse({ error: err?.message || String(err) });
    });
  }

  else if (msg.action === 'check') {
    if (!fromExtensionPage(sender) || !Number.isInteger(msg.tabId)) sendResponse({ ok: false, why: 'origin' });
    else {
      checkTab(msg.tabId, { design: msg.design !== false }).then(sendResponse, () => sendResponse({ ok: false, why: 'page' }));
      panelChecks.set(msg.tabId, checkTurns.get(msg.tabId));
    }
  }

  else if (msg.action === 'align' || msg.action === 'optical') {
    if (!fromExtensionPage(sender) || !Number.isInteger(msg.tabId)) sendResponse({ ok: false, why: 'origin' });
    else measureTab(msg.tabId, msg.action).then(sendResponse);
  }

  else if (msg.action === 'scan' && tabId) {
    sendScanToTab(tabId, { byHand: fromExtensionPage(sender) });
    sendResponse({ ok: true });
  }

  else if (msg.action === 'outlines') {
    if (fromExtensionPage(sender) && Number.isInteger(msg.windowId)) void showOutlines({ windowId: msg.windowId, tabId: msg.tabId, visible: msg.visible === true }).catch(() => {});
    sendResponse({ ok: true });
  }

  // Slop check's cards are open on the tab (popup/popup.js `tellPage`); `without`: the findings taken off its list.
  else if (msg.action === 'slop-cards') {
    if (fromExtensionPage(sender) && Number.isInteger(msg.tabId) && Array.isArray(msg.without)) {
      getState(msg.tabId).removed = msg.without.length;
      updateBadge(msg.tabId);
      chrome.tabs.sendMessage(msg.tabId, { action: 'slop-cards', without: msg.without }).catch(() => {});
    }
    sendResponse({ ok: true });
  }

  else if (msg.action === 'toggle-overlays' && tabId) {
    chrome.tabs.sendMessage(tabId, { action: 'toggle-overlays' }).catch(() => {});
    sendResponse({ ok: true });
  }

  // The side panel's and the popup's findings list (shared/findings-list.js): outline an element on hover, bring it
  // into view on a click.
  else if ((msg.action === 'highlight' || msg.action === 'reveal') && tabId) {
    chrome.tabs.sendMessage(tabId, { action: msg.action, selector: msg.selector, ...(msg.as ? { as: msg.as } : {}) }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'unhighlight' && tabId) {
    chrome.tabs.sendMessage(tabId, { action: 'unhighlight' }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'page-pointer-active' && tabId) {
    // The cursor back on the page takes the findings list's outline off.
    chrome.runtime.sendMessage({ action: 'page-pointer-active', tabId, ...(msg.pressed ? { pressed: true } : {}) }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'overlays-toggled' && tabId) {
    const state = getState(tabId);
    state.overlaysVisible = msg.visible;
    chrome.runtime.sendMessage({ action: 'overlays-toggled-broadcast', tabId, visible: msg.visible }).catch(() => {});
    sendResponse({ ok: true });
  }

  else if (msg.action === 'get-state' && tabId) {
    sendResponse(getState(tabId));
  }

  else if (msg.action === 'detector-error' && tabId) {
    // The content script could not complete a scan (snapshot too large, the
    // core refused the snapshot, ...). Tell the detector.
    void acceptScanMessage(tabId, msg.scanId, () => {
      reportScanFailure(tabId, msg.message || 'The detector could not run on this page.', msg.scanId);
    }).then(() => sendResponse({ ok: true }));
  }

  else if (msg.action === 'disabled-rules-changed') {
    // Re-scan every tab that has been scanned, and the one the detector shows (a restarted worker remembers none).
    const tabs = new Set([...tabState].filter(([, state]) => state.injected).map(([tid]) => tid));
    if (tabId) tabs.add(tabId);
    for (const tid of tabs) sendScanToTab(tid);
    sendResponse({ ok: true });
  }

  return true;
});

// On navigation, reset content-script state for any tracked tab (page reload destroys
// the content script). The detector shows the page unscanned; the person scans again.
chrome.webNavigation?.onCompleted?.addListener((details) => {
  if (details.frameId !== 0) return;
  void cancelTabScans(details.tabId);
  const state = tabState.get(details.tabId);
  if (!state) return;

  // Always clear: the content script is gone after reload, full stop. A stale
  // csInjected: true would make the next scan no-op against a tab with no listener.
  state.scanId = null;
  // A pick's check the navigation cut short no longer holds the badge: it shows the new page as unscanned.
  state.quietBadge = false;
  state.removed = 0;
  state.findings = [];
  state.url = '';
  state.scanComplete = false;
  state.scanning = false;
  state.scanError = null;
  state.injected = false;
  state.csInjected = false;
  state.overlaysVisible = true;
  updateBadge(details.tabId);
  chrome.runtime.sendMessage({ action: 'navigated', tabId: details.tabId }).catch(() => {});
});

// Clean up state when tabs close
chrome.tabs.onRemoved.addListener((tabId) => {
  void cancelTabScans(tabId);
  tabState.delete(tabId);
  closedOn.delete(tabId);
});
