// The walk's driver: the one tab a walk has, and every op the socket may ask of it (the walk protocol). It
// decides nothing: the session engine on the other end does the thinking. worker.js holds the socket and answers;
// guard.js says where the tab may be and what it may start.
import { ASK_AFTER_INPUT_MS, FRAME_TARGETS, MAX_OTHER_SITES, MAX_SITE_QUESTIONS, admit, isConsentPage, isOwnPage, arm, askable, held, onSite, onlyThisTab, popupWatch, reads, refuseDownload, siteOrigins, stillHome, webOrigin } from './guard.js';
import { COPY } from './panel/copy.js';
import { helpers, newDocument, noSecrets, pageWorld } from './page-helpers.js';
import { asksForPassword, isSignInPage, lookInPage, signingIn } from './signin.js';
import { seenAs } from './sight.js';
import { INSPECTS } from './inspect.js';

/** What filming a wait needs, and nothing that closes or steers a target. */
const CDP_METHODS = new Set(['Page.startScreencast', 'Page.stopScreencast', 'Page.screencastFrameAck']);

/**
 * Marks an `open` as the person's own agent's (agent.js): a key no socket message can carry, so a server's walk can
 * never become one. Such a walk takes its allow-list from the op alone and never adopts the person's tab.
 */
export const AGENT = Symbol('agent');

/** The one tab this worker walks, while it does. */
export let walk = null;

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

export function fail(name, message) {
  const err = new Error(message);
  err.name = name;
  return err;
}

/** Where what the tab does is told: the worker's socket, once it has said so. */
let through = () => undefined;
export function speak(to) { through = to; }

/**
 * What the rest of the extension hangs on a walk: `opened` runs once the debugger is on the tab and the guard is
 * armed, before the tab goes anywhere; `closing` while the debugger can still reach the tab; `closed` with why the
 * walk let go of it (`closed`, or Chrome's reason for a detach); `said` hears every event told; `event` every
 * debugger event of the walked tab; `withheld` each write the Fetch hold kept back while paused at a sign-in.
 */
export const hooks = { opened: [], closing: [], closed: [], said: [], event: [], held: [], withheld: [] };

/**
 * Set while the walk is paused, by the person or at a sign-in: no picture is taken and nothing of the page (its
 * address, a dialog's text, a frame, what the guard stopped) goes to the other end. Only these do: what the person
 * did, and the walk's own end. The guard keeps holding the tab as ever.
 */
let hush = false;
export const hushed = () => hush;

/**
 * Counts each time the walk stops walking (paused, taken over, ended): an op that sees it change while it runs was
 * overtaken by it (control.js). Typing and clicking look between their keys and presses too.
 */
let fences = 0;
export const fenced = () => fences;
export function fence() {
  fences += 1;
  // Writes opened for a deed close with it: whatever stops the walk walking settles that deed.
  shutWrites();
}

/**
 * The write hold: every write the tab sends is held, unless writes are open: by the server's `writes`, or
 * by the person's Yes to a deed ({@link letWrite}). The person drives once they took the tab over. Paused at a sign-in
 * (which a page can bring on itself, never a take-over), only what the tab sends soon after the person's own press or
 * key in it is theirs ({@link feelInput}): a page's timer or autosave stays held. A plain pause holds them as walking does.
 */
let driver = { by: null, since: 0 };
export function drivenBy(by) { if (by !== driver.by) { driver = { by, since: Date.now() }; restoring = heldMayChange(); } }
/** How long after the person's own press or key, at a sign-in pause, what the tab sends is taken for theirs. */
export const INPUT_WINDOW_MS = 5000;
/** When the person last pressed or typed in the tab while it was paused at a sign-in. */
let touched = -Infinity;
const persons = (at) => driver.by === 'takeover' || (driver.by === 'sign-in' && touched >= driver.since && at - touched <= INPUT_WINDOW_MS);
// A free walk (`open`'s `free`) holds no write: its server asks before a submit instead, and so does control.js.
const holding = (tab, at) => !tab.free && !tab.writesOpen && !persons(at);
/** Whether the walk's writes are held right now, for the network rules beside this hold (net-hold.js). */
export const writesHeld = (at = Date.now()) => Boolean(walk) && holding(walk, at);
/**
 * Whether writes are held beyond the walked tab (a tab it opened, a worker): as `writesHeld`, but not lifted by the
 * moments after the person's own press or key at a sign-in, which is theirs in the tab, never a worker's or a popup's
 * (cross-model read). Lifted by an open write window, a take-over, and a free walk alone.
 */
export const writesHeldElsewhere = () => Boolean(walk) && !walk.free && !walk.writesOpen && driver.by !== 'takeover';
/**
 * The origin boundary (REN-3192): whether nothing the walk causes may write outside its own origins right now, from a
 * frame, a popup or a worker, whatever the write hold says. Up while the walk drives, through any write window and any
 * sign-in pause (a page can bring one on itself); down while the person drives (taken over), on a `free` walk (its
 * server asks before a submit, and its page may write to any origin but ours), and for the person's own agent, trusted
 * at the agent (REN-2053).
 */
export const boundaryHeld = () => Boolean(walk) && !walk.free && !walk.agent && driver.by !== 'takeover';
/**
 * At a sign-in pause, the origin of the tab's top document: what it sends itself is the person signing in, and a sign-in
 * on another site posts to itself step after step (Google, Okta, Auth0). Its frames and workers stay held. Else `null`.
 */
export const signingInFrom = () => (walk && driver.by === 'sign-in' ? webOrigin(walk.url) : null);
/** Every host a frame of the walked tab was loaded from, this walk: what its workers and popups start is held too. */
export const frameHosts = () => [...(walk?.frameHosts ?? [])];
/** An address's host by name, lower case, no trailing dot; `null` when it has none (about:blank, data:). */
const hostOf = (url) => { try { return new URL(url).hostname.toLowerCase().replace(/\.$/, '') || null; } catch { return null; } };
/**
 * A page loading in or beside the walked tab (a frame's, a popup's): its host joins what the network rules hold
 * (net-hold.js ELSEWHERE_OUT and the hold), so a worker it starts never runs ahead of them. Resolves once they have it;
 * rules Chrome won't take end the walk (net-hold.js).
 */
function frameLoads(tab, url) {
  const host = hostOf(url);
  if (!host) return Promise.resolve();
  // A host already asked for gives back that ask, settled or not: a second frame from it, asked for while its rules are
  // still going in, waits for them as the first does (Greptile on #1945).
  const loading = (tab.frameLoading ??= new Map()).get(host);
  if (loading) return loading;
  (tab.frameHosts ??= new Set()).add(host);
  restoring = heldMayChange();
  tab.frameLoading.set(host, restoring);
  return restoring;
}
/** Every frame already in the tab (an adopted tab's, or one the debugger came back to): their hosts, as above. */
function noteFrames(tab, tree) {
  const urls = [];
  const each = (node) => { if (node !== tree) urls.push(node.frame.url); for (const child of node.childFrames ?? []) each(child); };
  each(tree);
  return Promise.all(urls.map((url) => frameLoads(tab, url)));
}
/** Tells whoever follows the hold that it may have changed: resolves once they have caught up. */
const heldMayChange = () => Promise.all(hooks.held.map((hook) => Promise.resolve().then(hook).catch(() => undefined)));
/** The guard's latest change, until Chrome has it: the network rules a hand-back or a write window calls for. */
let restoring = Promise.resolve();
/**
 * Resolves once the walk is guarded as it stands: its network rules caught up with the last change of who drives or of
 * the write hold, and a debugger that came back armed again, with the page checked against the walk's sites. Every op
 * that acts waits on it (control.js `clear`), so none runs in between. A guard that can't be put back ends the walk.
 */
export async function guardReady() {
  for (;;) {
    await restoring;
    const tab = walk;
    if (!tab) return;
    // Getting back on: nothing acts until the debugger is back, armed, and the page checked. Pushed off, between tries:
    // refused, never let through (cross-model read); the walk's own op tries again once the tab is back.
    if (tab.attaching) { await tab.attaching; continue; }
    if (tab.lost) throw fail('Paused', 'the journey lost its tab for a moment; try again');
    // A frame being guarded: its hold and its host's rules first.
    if (tab.arming?.size) { await Promise.allSettled([...tab.arming]); continue; }
    return;
  }
}
/** Counts each close: a Yes given after one opens nothing (a late Yes to a deed the server already gave up on). */
let writesShut = 0;
export const writesNow = () => writesShut;
function shutWrites() {
  writesShut += 1;
  if (walk) walk.writesOpen = false;
  restoring = heldMayChange();
}
/** The person said Yes to a deed, asked when the closes stood at `asked`: its writes go out until the server closes them, or the walk stops walking. */
export function letWrite(asked) {
  if (walk && asked === writesShut) walk.writesOpen = true;
  restoring = heldMayChange();
  return restoring;
}

/**
 * Network on, with the tab's service workers bypassed: a write a service worker would answer or send for the page
 * passes the walk's Fetch hold instead (the server's own browser bypasses them for its hold too). Chrome keeps the
 * bypass only while Network is on (measured: `Network.disable` drops it), so a pause leaves Network on. A tab that
 * will not be bypassed is not walked.
 */
async function watchNetwork() {
  await cmd('Network.enable');
  await cmd('Network.setBypassServiceWorker', { bypass: true });
}
const overtaken = (at) => { if (fences !== at) throw fail('Paused', 'the journey was paused before this was done'); };
// `answered`: a pause during a question settles it, and the other end waits on that answer. `note`: a code, never the page.
// `sign-in-page`: the one still of a sign-in page, taken as the walk paused there (`signInStill`).
const TOLD_WHILE_HUSHED = new Set(['paused', 'resumed', 'takeover', 'handback', 'stopped', 'detached', 'answered', 'note', 'sign-in-page']);

/** Tells the other end, and whoever in here listens. */
export function say(message) {
  if (!hush || TOLD_WHILE_HUSHED.has(message.event)) through(hush && message.url !== undefined ? { ...message, url: '' } : message);
  for (const heard of hooks.said) heard(message);
}

/** What went wrong in here that the other end would not otherwise hear of: a code each, never a message, a host or an address. */
const NOTES = ['net-rules', 'tab-query', 'continue-refused', 'withheld', 'download-kept'];
/** Those told since the last hand-off ({@link unnote}): each once a walk, however often it is tried again. */
const noted = new Set();
export function note(what, why) {
  const key = `${what}:${why ?? ''}`;
  if (!NOTES.includes(what) || noted.has(key)) return;
  noted.add(key);
  say({ event: 'note', what, ...(why ? { why } : {}) });
}
export function unnote() { noted.clear(); }

/** What the tab sent that the walk kept from going out: writes held, and writes refused off its site. */
const writesOf = (tab) => ({ held: tab.heldWrites ?? 0, refused: tab.refusedWrites ?? 0 });

/** The origins the hand-off allowed beyond this machine (guard.js `admit`). */
let granted = [];
/**
 * `strict`: a journey the person's own agent started with no press (REN-3189). It goes only to the sites the person
 * always allows that it was taken on for (`granted`, its start first), never to this machine's other ports, writes only
 * there (a deed the server approved opens them, as on any journey), and is never filmed, so its pill and Stop stay in view.
 */
let strict = false;
export function grant(origins, { agentJourney = false } = {}) {
  // Exact origins, never our own app's (cross-model read): every path a walk opens by takes its sites from here.
  granted = (Array.isArray(origins) ? origins : []).filter((origin) => typeof origin === 'string' && webOrigin(origin) === origin && !isOwnPage(`${origin}/`));
  strict = agentJourney === true;
}

/**
 * The origins one `open` may walk: what the hand-off granted, less whatever the op's own list leaves out. The server
 * names the walk's one origin on `open`; it can hold a walk to fewer origins than its hand-off allowed, never to one more.
 */
const allowedFor = (allow) => (Array.isArray(allow) ? granted.filter((origin) => allow.includes(origin)) : granted).filter((origin) => !isOwnPage(`${origin}/`));

/** The window a walk opens in: the one its hand-off came from, so the tab appears beside the page that started it. */
let home = null;
export function openIn(windowId) { home = typeof windowId === 'number' ? windowId : null; }

/**
 * The person's own tab a walk the account worker started is to walk (`{ tabId, site, device }`, `device` one of DEVICES or none), or
 * null: the walk opens a tab of its own.
 * Such a walk opens and closes no tab, starts where the tab is, keeps its size, takes stills only, and may go to
 * another site when the person says yes (guard.js `askable`).
 */
let adopted = null;
export function adoptIn(tab) { adopted = tab; }

/**
 * A walk watched from the terminal (its page's address says `from=terminal`): the tab of the page that handed it over,
 * or null. That page goes once the walk's own tab is open, and the walk's own tab goes when the walk lets go of it: the
 * terminal shows the steps, and opens the result.
 */
let terminal = null;
export function watchedFromTerminal(pageTabId) { terminal = typeof pageTabId === 'number' ? pageTabId : null; }

/** Whom to ask before a deed or another site (control.js): resolves to `yes`, `no`, or `void` when the walk stopped walking. */
let asker = async () => 'no';
export function onAsk(listener) { asker = listener; }

/**
 * Whether the walked tab of the person's own walk may go to `url`, another site: only when the person says yes to it,
 * which makes it the walk's for the rest of it. Asked only of a move the walk's own click or key made, never while
 * going back, paused or already asking, once per site, and only so many times (guard.js). A No is kept: that site is
 * refused unasked from then on. The other end hears the question and its answer before the move goes on or fails.
 */
async function mayGo(url) {
  const tab = walk;
  const origin = webOrigin(url);
  if (!tab?.adopted || !askable(url, tab.allowed) || tab.refused.has(origin) || tab.goingBack || tab.asking || hush) return false;
  if (!(Date.now() - tab.lastInputAt <= ASK_AFTER_INPUT_MS) || tab.sites >= MAX_OTHER_SITES || tab.questions >= MAX_SITE_QUESTIONS) return false;
  tab.questions += 1;
  tab.asking = true;
  say({ event: 'asking', kind: 'go', origin });
  const said = await asker({ kind: 'go', what: new URL(url).host });
  tab.asking = false;
  say({ event: 'answered', kind: 'go', origin, said });
  if (walk !== tab || said === 'void') return false;
  if (said === 'no') { for (const one of siteOrigins(origin)) tab.refused.add(one); return false; }
  tab.sites += 1;
  tab.allowed.push(...siteOrigins(origin));
  // The network rules hold what the new site starts (its workers, its tabs) before its page loads (cross-model read).
  await heldMayChange();
  if (walk !== tab) return false;
  // The move goes on from the Yes: a redirect it makes to yet another site may still be asked about.
  tab.lastInputAt = Date.now();
  return true;
}

/**
 * The widths a walk of the person's own tab may run at, picked in the side panel: the server's own sizes for
 * them (its `mobile` and `tablet`). Desktop is not here: the tab keeps its own size. Both take touch and name
 * themselves as Chrome on Android, a phone as a mobile one.
 *
 * At the screen's own pixel density, as a desktop walk is, not one device pixel a CSS pixel: Chrome takes every
 * picture of a tab whose density differs from its screen's by laying it out again at that density for the moment,
 * which on a 2x screen drew the page at a quarter of its size and back on every film frame (the flicker beside the
 * page) and put a press made meanwhile at twice its coordinates. Its pictures are drawn back down to the CSS size.
 */
export const DEVICES = { tablet: { width: 820, height: 1180, phone: false }, phone: { width: 390, height: 844, phone: true } };

/** What the tab says it is at `device`: this Chrome's own version, on Android. */
function agentOf(device) {
  const major = /Chrome\/(\d+)/.exec(navigator.userAgent)?.[1] ?? '120';
  const mobile = DEVICES[device].phone;
  const brands = navigator.userAgentData?.brands ?? [];
  return {
    userAgent: `Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${major}.0.0.0${mobile ? ' Mobile' : ''} Safari/537.36`,
    userAgentMetadata: { brands, platform: 'Android', platformVersion: '10', architecture: '', model: mobile ? 'K' : '', mobile },
  };
}

/** Lays the walked tab out as `device` (DEVICES); the tab as it is for any other. */
async function sizeTo(device) {
  const size = DEVICES[device];
  if (!size) return;
  walk.sized = device;
  // Kept beyond this worker: one Chrome ends mid-journey leaves the tab to the next to give back (`giveBack`).
  await chrome.storage.session.set({ sizedTab: { tabId: walk.tabId, device } }).catch(() => undefined);
  await cmd('Emulation.setDeviceMetricsOverride', { width: size.width, height: size.height, deviceScaleFactor: 0, mobile: true });
  await cmd('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await cmd('Emulation.setUserAgentOverride', agentOf(device));
}

/**
 * Gives the tab its own size back, before the debugger leaves it: past `cmd`, which refuses once the walk is ending.
 * A debugger that left without this (Cancel on Chrome's bar) is `unstick`'s.
 */
async function unsize(tab) {
  if (!tab?.sized) return;
  tab.sized = false;
  const to = sendTo(tab.tabId);
  await Promise.all([to('Emulation.clearDeviceMetricsOverride'), to('Emulation.setTouchEmulationEnabled', { enabled: false }), to('Emulation.setUserAgentOverride', { userAgent: '' })]
    .map((done) => done.catch(() => undefined)));
  await chrome.storage.session.remove('sizedTab').catch(() => undefined);
}

/** The walked tab's page, loaded again once under its new size and user agent, before anything is taken of it. */
async function reloadSized() {
  const page = watch();
  const was = walk.loader;
  try {
    await cmd('Page.reload');
    await page.wait((e) => e.kind === 'lifecycle' && e.name === 'load' && e.loaderId !== was, OPEN_MS, 'slow').catch(() => undefined);
  } finally {
    page.stop();
  }
}

/** Whether the walked tab is on a site the walk only looks at: another site the person let it go to. */
export const lookOnly = () => Boolean(walk?.adopted && !stillHome(walk.url, walk.writable));

/** A debugger command on a tab, or on one of its frames' own targets (`sessionId`), as Chrome answers it. */
export const send = (tabId, method, params, sessionId) => chrome.debugger.sendCommand(sessionId ? { tabId, sessionId } : { tabId }, method, params);
const sendTo = (tabId, sessionId) => (method, params) => send(tabId, method, params, sessionId);

/** The tab's requests are no longer held, before the debugger leaves it: past `cmd`, which refuses once the walk is ending. */
async function unhook(tab) {
  shutWrites();
  tab.writesOpen = false;
  for (const sessionId of tab.frames ?? []) await send(tab.tabId, 'Fetch.disable', undefined, sessionId).catch(() => undefined);
  await send(tab.tabId, 'Fetch.disable').catch(() => undefined);
}

/**
 * A frame in a process of its own, handed over waiting before it runs (guard.js `arm`, REN-3192): the guard goes on it,
 * as on the walked page, then it runs. Its requests are judged as a frame's are (reads go anywhere, writes only to the
 * walk's sites, and held as the walk's are), a sign-in page it goes to pauses the walk, and frames inside it come the
 * same way. One the guard can't be put on is left waiting: it never runs.
 */
function frameAttached(params) {
  const tab = walk;
  if (!tab) return Promise.resolve();
  // Until the guard is on it, nothing the walk does goes ahead (`guardReady`): a frame already running on an adopted or
  // re-armed tab has no hold before then (cross-model read).
  const arming = armFrame(tab, params);
  (tab.arming ??= new Set()).add(arming);
  void arming.finally(() => tab.arming.delete(arming));
  return arming;
}
async function armFrame(tab, { sessionId, targetInfo, waitingForDebugger }) {
  if (typeof sessionId !== 'string' || targetInfo?.type !== 'iframe') return;
  const to = sendTo(tab.tabId, sessionId);
  // Known from its first moment, before any await: frames it already holds, which its own auto-attach hands over as it
  // is turned on, are heard and guarded too (cross-model floor read on #1950). Its top frame is the target itself.
  (tab.frames ??= new Set()).add(sessionId);
  (tab.frameTargets ??= new Map()).set(sessionId, { targetId: targetInfo.targetId, url: targetInfo.url });
  try {
    await to('Fetch.enable', { patterns: [{ urlPattern: '*', requestStage: 'Request' }] });
    await to('Page.enable');
    await to('Network.enable');
    // As on the walked page: what a service worker would answer for the frame passes its hold instead.
    await to('Network.setBypassServiceWorker', { bypass: true });
    await to('Target.setAutoAttach', FRAME_TARGETS);
    // Its host is held before it runs (one already running, from now): what its workers start too (cross-model read).
    await frameLoads(tab, targetInfo.url);
    if (walk !== tab) return;
    if (waitingForDebugger !== false) await to('Runtime.runIfWaitingForDebugger');
  } catch {
    // One waiting is left waiting: it never runs. One already running when handed over can't be left unguarded: the
    // walk ends rather than drive beside it.
    if (waitingForDebugger === false && walk === tab) void endWalk({ event: 'stopped', by: 'guard', reason: 'unguarded' }, 'unguarded');
  }
}

/** Google's embedded sign-in buttons and One Tap: a frame that offers a sign-in, not one. */
const signInButton = (url) => {
  try { const at = new URL(url); return at.hostname === 'accounts.google.com' && at.pathname.startsWith('/gsi/'); } catch { return false; }
};

/** What a frame's own target says (`frameAttached`): only from one the guard is on. */
function frameEvent(sessionId, method, params) {
  const tab = walk;
  if (!tab) return;
  if (method === 'Target.attachedToTarget') { if (tab.frames?.has(sessionId)) void frameAttached(params); return; }
  if (method === 'Target.detachedFromTarget') { tab.frames?.delete(params.sessionId); tab.frameTargets?.delete(params.sessionId); return; }
  if (!tab.frames?.has(sessionId)) return;
  // Told which frame it came from: a hook that cares only about the walked page leaves these be.
  for (const hook of hooks.event) hook(method, params, sessionId);
  switch (method) {
    case 'Fetch.requestPaused': {
      // A frame's own requests: never the top of the walked page (no main frame here), held as the walk's writes are,
      // with what the page's own get beside that: a sign-in the person is doing, and on a `free` walk, writes from its
      // own site's frames to where they post (as the page's, below in `onEvent`).
      const url = params.request?.url;
      const signIn = heldAtSignIn && isSignInPage(url) ? [webOrigin(url)] : [];
      const allowed = signIn.length ? [...tab.allowed, ...signIn] : tab.allowed;
      const writable = [...tab.writable, ...signIn, ...(tab.free && !lookOnly() ? [webOrigin(url)] : [])];
      const holds = holding(tab, Date.now());
      const atSignIn = driver.by === 'sign-in';
      // A frame inside it, before its page loads: its host joins the network rules first, as on the page.
      const ready = params.resourceType === 'Document' ? frameLoads(tab, url) : Promise.resolve();
      void ready.then(() => (walk !== tab || tab.ending ? undefined : held(sendTo(tab.tabId, sessionId), params, null, allowed, writable, (refused) => say({ event: 'blocked', what: 'frame', url: refused }), holds, tab.agent).then((became) => {
        // Counted as the page's are, and a write held at a sign-in tells the panel so (cross-model read).
        if (became === 'refused' && !reads(params)) tab.refusedWrites = (tab.refusedWrites ?? 0) + 1;
        if (became === 'held') {
          tab.heldWrites = (tab.heldWrites ?? 0) + 1;
          if (atSignIn) for (const hook of hooks.withheld) hook();
        }
      })));
      break;
    }
    case 'Page.frameNavigated': {
      // The frame's own top document (the target's frame: it has a parent, in the walked page) and where it is now:
      // what a press inside it is judged by (driver.js `frameAt`). A sign-in page there pauses the walk, as on the
      // page. Not a sign-in button: "Sign in with Google" and One Tap are frames on Google's sign-in host (/gsi/) on
      // many pages that only offer it. A frame's 401 doesn't either: Chrome asks no password for another site's frame.
      const own = tab.frameTargets?.get(sessionId);
      const root = own && params.frame?.id === own.targetId;
      if (root) own.url = params.frame.url;
      if (root && !heldAtSignIn && isSignInPage(params.frame?.url) && !signInButton(params.frame?.url)) spotted();
      break;
    }
  }
}

/** The walk lets go of the tab, whoever ended it. The debugger is already off, or never coming back. */
async function letGo(tab, why) {
  hush = false;
  // However it ended (Cancel on Chrome's debugging bar too: Greptile on this PR), what the persona left typed is said,
  // unless the tab itself went.
  if (why === 'target_closed') tab.leftTyped = [];
  else if (!tab.leftTyped) rememberTyped(tab);
  if (tab.grouped) await chrome.tabs.ungroup(tab.tabId).catch(() => undefined);
  for (const hook of hooks.closed) { try { await hook(why, tab); } catch { /* a listener's failure is its own */ } }
}

/** Ends the walk from in here: the debugger leaves at once, and the other end is told why. */
export async function endWalk(told, why, { tidy = false } = {}) {
  const tab = walk;
  if (!tab) return;
  rememberTyped(tab);
  tab.ending = true;
  if (tidy) for (const hook of hooks.closing) { try { await hook(tab); } catch { /* the tab may be gone */ } }
  if (walk !== tab) return;
  walk = null;
  await unsize(tab);
  await unhook(tab);
  await chrome.debugger.detach({ tabId: tab.tabId }).catch(() => undefined);
  say({ ...told, writes: writesOf(tab) });
  await letGo(tab, why);
}

/** A debugger command on the walked tab. Chrome rejects with the protocol's error as JSON text: only its message is kept. */
async function cmd(method, params) {
  // Once the walk is ending, nothing more reaches the tab: not an op a pause held, not the rest of one under way.
  if (!walk || walk.ending) throw fail('OutingClosed', 'no tab is open');
  const own = method.startsWith('Input.');
  if (own) ownInput.busy += 1;
  try {
    return await chrome.debugger.sendCommand({ tabId: walk.tabId }, method, params);
  } catch (err) {
    let message = String(err?.message ?? err);
    try { message = JSON.parse(message).message ?? message; } catch { /* not JSON: as it came */ }
    // On the tab, and refused it while another extension's frame is in the page: as good as pushed off (`lost`).
    if (message.includes('URL of different extension') && walk) void lost(walk);
    throw fail('Error', message);
  } finally {
    if (own) { ownInput.busy -= 1; ownInput.at = Date.now(); }
  }
}

/** The walk's own presses and keys under way, and when the last one was answered: Chrome makes them trusted too. */
const ownInput = { busy: 0, at: -Infinity };
/** How long after its own press or key is answered the page may still be telling of it. */
const OWN_INPUT_MS = 250;

/*
 * The person's own press or key in the tab, told by the walk's world (never the page's, which cannot reach its
 * binding), and only if Chrome made it: a page can dispatch a pointerdown or a keydown, never a trusted one. Not a
 * submit or a click, which a page's `requestSubmit()` or a label can bring about. Installed before the page's own
 * scripts, so it hears first.
 */
const FELT = '__impeccableWalkFelt';
function feelInput(binding) {
  if (globalThis.__impeccableWalkFeels) return;
  globalThis.__impeccableWalkFeels = true;
  for (const type of ['pointerdown', 'keydown']) addEventListener(type, (event) => { if (event.isTrusted) globalThis[binding]?.(type); }, { capture: true, passive: true });
}
hooks.opened.push(async (tab, again = false) => {
  const source = `(${feelInput})(${JSON.stringify(FELT)})`;
  await cmd('Runtime.enable');
  await cmd('Runtime.addBinding', { name: FELT, executionContextName: LOOKOUT });
  await cmd('Page.addScriptToEvaluateOnNewDocument', { source, worldName: LOOKOUT });
  // A document already there (the person's own tab, or the debugger back on it) is felt from now on.
  if (tab.adopted || again) await inLookout(source);
});

function within(work, ms, message) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(fail('TimeoutError', message)), ms);
    work.then((value) => { clearTimeout(timer); resolve(value); }, (err) => { clearTimeout(timer); reject(err); });
  });
}

/**
 * A wait's film: pictures of the walk's own viewport, one after another, each sent as a screencast frame.
 *
 * Chrome's own screencast films the tab's box in the window. A walk lays its page out at a size of its own
 * (`setViewport`), which a person's window seldom is, so those frames were the window's shape, not the page's: a
 * strip of nothing beside the page, and a size that changed with the window (705x441, 700x450 for a 1440x900 page).
 * The replay lays a step's film over its stills, so every frame must be the still's own picture, smaller. These are:
 * the same viewport the stills are taken of, scaled to fit what was asked for (the engine asks for one no wider than
 * 720: half a desktop's still, a phone's whole).
 *
 * How often one is sent. The engine keeps a frame only when it arrives 70 ms or more after the last it kept
 * (the server's least gap between film frames), and its own browser's screencast, a frame every 16 ms, gives it one
 * about every 83. A picture here costs about 66 ms (48 to take, 18 to make smaller), so sent as fast as they came
 * they arrived 67 ms apart and the engine kept every other one: half the film a review's replay has. Each is now
 * sent no sooner than this after the last, which the engine keeps every one of.
 */
const FILM_GAP_MS = 84;
/**
 * How long one picture may take. One asked for as the page leaves for another is never answered (Chrome drops it with
 * the old document, and rejects it only when the debugger leaves), so it is given up on and the next one asked for.
 */
const FILM_SHOT_MS = 150;
/** The least time between two pictures asked for when one fails at once. */
const FILM_RETRY_MS = 45;
let filmed = 0;

/**
 * A film's picture and the walk's pointer never overlap. Measured (Chrome for Testing on a 2x Mac display, the tab at
 * the engine's 1280x800, scale 1): a mouse event Chrome takes while `Page.captureScreenshot` runs lands at twice its
 * coordinates, so a click on a link at (1150, 32) reached the page at (2300, 64), on nothing (a test app's login links,
 * which never navigated). The film takes no picture while the pointer acts, and the pointer waits out the one being
 * taken, no longer than a picture may take (`FILM_SHOT_MS`): one Chrome never answers is not one it is taking.
 */
let capturing = null;
let pointing = 0;
async function pointer(work) {
  pointing += 1;
  try {
    if (capturing) await Promise.race([capturing, sleep(FILM_SHOT_MS)]);
    return await work();
  } finally {
    pointing -= 1;
  }
}
/** Set while the person has taken the tab over (control.js): the film takes nothing of what they do. */
let theirs = false;
export function personHas(on) { theirs = on; }
/** Whether the film takes nothing now: paused, the person's, or after a sign-in until the server's scripts are back on (`seal`). */
const blind = (tab) => hush || theirs || Boolean(tab.withdrawn && tab.secret);

async function roll({ format = 'jpeg', quality = 50, maxWidth, maxHeight }) {
  await cut();
  const tab = walk;
  if (!tab) throw fail('OutingClosed', 'no tab is open');
  if (hush) throw fail('Paused', 'no film starts while the journey is paused');
  // Filming veils the pill (badge.js): a journey nobody pressed Start on keeps its Stop in view instead.
  if (tab.strict) throw fail('NotSupported', 'a journey your agent started is not filmed, so its Stop stays in view');
  const film = { on: true, id: (filmed += 1), done: null, last: '', sentAt: 0 };
  tab.film = film;
  film.done = (async () => {
    while (film.on && walk === tab) {
      // Paused, or in the person's hands: the film stands still, taking nothing, until the walk goes on (or the film is cut).
      if (blind(tab)) { await sleep(FILM_RETRY_MS); continue; }
      const started = Date.now();
      try {
        let size = tab.viewport;
        if (!size) {
          const { cssLayoutViewport } = await cmd('Page.getLayoutMetrics');
          size = { width: cssLayoutViewport.clientWidth, height: cssLayoutViewport.clientHeight };
        }
        const scale = Math.min(1, maxWidth > 0 ? maxWidth / size.width : 1, maxHeight > 0 ? maxHeight / size.height : 1);
        if (blind(tab)) continue;
        // A sign-in on the page is a pause before it is a picture; a page that cannot be read is not filmed.
        const seen = await look();
        if (signInShows(tab, seen)) { spotted(); continue; }
        if (!seen || blind(tab)) { await sleep(FILM_RETRY_MS); continue; }
        // Its secret fields covered first, and kept so from frame to frame (`cover`); one that could not be is not filmed.
        const covered = await cover(true);
        if (Date.now() >= covered) { await sleep(FILM_RETRY_MS); continue; }
        // Not while the pointer acts (`pointer`): nothing awaited between this and the picture.
        if (pointing > 0) { await sleep(FILM_RETRY_MS); continue; }
        // Taken exactly as a still is (`screenshot`): the viewport, whole. It is made smaller here.
        const asked = cmd('Page.captureScreenshot', { format: 'jpeg', quality: 80, captureBeyondViewport: false });
        const taking = asked.then(() => undefined, () => undefined);
        capturing = taking;
        void taking.then(() => { if (capturing === taking) capturing = null; });
        const shot = await Promise.race([asked, sleep(FILM_SHOT_MS).then(() => null)]);
        // Nor one back after its cover may have come off.
        if (!shot || Date.now() >= covered) continue;
        // Seen as its still is: at the still's size (`stillSize`), then made smaller.
        const frame = await smaller(await seenAs(shot.data, 'jpeg', 80, stillSize(tab)), Math.round(size.width * scale), Math.round(size.height * scale), format, quality);
        if (!film.on || walk !== tab) break;
        // Taken as the walk was paused or taken over: never sent.
        if (blind(tab)) continue;
        // A page that has not changed is not sent again: a film held open (the walk paused mid-wait) would otherwise send the same picture until it ends.
        if (frame === film.last) continue;
        // Held until the last one sent is `FILM_GAP_MS` old: paced where it is sent, so a picture that took longer or
        // shorter to take does not close the gap. In short sleeps, so a film that is cut is not kept waiting on one.
        while (film.on && walk === tab && Date.now() - film.sentAt < FILM_GAP_MS) await sleep(Math.min(8, FILM_GAP_MS - (Date.now() - film.sentAt)));
        if (!film.on || walk !== tab) break;
        if (blind(tab)) continue;
        film.last = frame;
        film.sentAt = Date.now();
        say({ event: 'cdp', method: 'Page.screencastFrame', params: { data: frame, sessionId: film.id, metadata: { deviceWidth: size.width, deviceHeight: size.height, pageScaleFactor: 1, offsetTop: 0, scrollOffsetX: 0, scrollOffsetY: 0, timestamp: Date.now() / 1000 } } });
      } catch {
        // A picture the tab would not give is not a frame; the next one may be: asked for after a moment, not at once.
        await sleep(Math.max(0, FILM_RETRY_MS - (Date.now() - started)));
      }
    }
  })();
}

/**
 * The size a still of `tab` is drawn at, and its pixels a CSS pixel: a tab laid out at the screen's density (`sizeTo`,
 * `setViewport`) is drawn back down to the density asked for. None for the person's own tab, taken as Chrome gives it.
 */
function stillSize(tab) {
  const view = tab.sized ? { ...DEVICES[tab.sized], scale: 1 } : tab.viewport;
  return view ? { width: Math.round(view.width * view.scale), height: Math.round(view.height * view.scale), scale: view.scale } : null;
}

/**
 * A picture (base64) drawn at `width` by `height`, as base64 again: the whole of it, or the part `from` (fractions of
 * it). With `keep`, one already that size (and in `format`) comes back as it came.
 */
async function smaller(data, width, height, format, quality, { from, keep } = {}) {
  const picture = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (ch) => ch.charCodeAt(0))], { type: 'image/jpeg' }));
  const canvas = new OffscreenCanvas(width, height);
  const { width: w, height: h } = picture;
  // Already that size: as it came, not drawn and made again.
  if (keep && !from && w === width && h === height) { picture.close(); return data; }
  if (from) canvas.getContext('2d').drawImage(picture, from.x * w, from.y * h, from.width * w, from.height * h, 0, 0, width, height);
  else canvas.getContext('2d').drawImage(picture, 0, 0, width, height);
  picture.close();
  const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: `image/${format}`, quality: quality / 100 })).arrayBuffer());
  let text = '';
  for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(text);
}

/** A picture (base64) again as WebP at `quality`, its own size: as a step's small copy is. */
export async function asWebp(data, quality = 80) {
  const picture = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (ch) => ch.charCodeAt(0))]));
  const { width, height } = picture;
  picture.close();
  return smaller(data, width, height, 'webp', quality);
}

/** Ends the film under way, if there is one: no frame of it is sent once this has returned. */
async function cut() {
  const film = walk?.film;
  if (!film) return;
  film.on = false;
  walk.film = null;
  await film.done;
  if (!stills) await cover(false);
}

/**
 * Set while the person has taken the tab over at a sign-in (control.js): the walk does nothing then, so what the tab
 * does is the person signing in (or the page they are on). Only then may the tab go to a sign-in page (signin.js)
 * and send it what it asks.
 */
let heldAtSignIn = false;

/**
 * The walk is paused: from here nothing is taken or told of the page, and the network is not heard, until
 * {@link unhold}, but for the one still of a sign-in page taken as it pauses (`signInStill`). `signIn` when it is held
 * at a sign-in.
 */
export async function hold(signIn = false) {
  heldAtSignIn = signIn;
  hush = true;
}

/** The walk goes on: the network is watched again, afresh, and the other end is told where the tab now is. */
export async function unhold() {
  heldAtSignIn = false;
  if (!hush) return;
  hush = false;
  const tab = walk;
  if (!tab) return;
  // What the network was busy with went unheard while paused: only what it asks from now on counts.
  tab.inflight.clear();
  tab.quietSince = Date.now();
  say({ event: 'url', url: tab.url });
}

/** The world the walk reads the page in for itself (signin.js), never the page's own. */
const LOOKOUT = 'impeccable-walk-lookout';

/*
 * What the server put in the page never meets the person signing in. At a sign-in pause or a take-over its
 * scripts for new documents are taken off the tab ({@link seal}), so no page the person opens then runs them. Before
 * the walk's next op ({@link fresh}):
 *   1. A sign-in on the page keeps them off, so the page the person signs in on runs none of them.
 *   2. `window.name` is cleared: it outlives a navigation on the same site.
 *   3. The scripts go back on, and run once in a document that started without them.
 * The page is never left or loaded again to clean it: that reuses one-time links, gets a posted form's result again,
 * and adds a history entry. So code the server put in a document from before the pause (a listener copying keys)
 * stays in it, as does what it wrote to the address or the site's storage. Only fixed page reads close that.
 */
export function seal(kind = 'sign-in') {
  const tab = walk;
  if (!tab) return;
  tab.seals = (tab.seals ?? 0) + 1;
  // Sent before anything else the tab is told: a sign-in page the guard is about to let load gets none of them.
  for (const script of tab.newDocument ?? []) {
    if (script.identifier) takeOff(tab, script.identifier);
    script.identifier = null;
  }
  tab.secret = kind === 'sign-in' || Boolean(tab.withdrawn && tab.secret);
  tab.withdrawn = true;
}

/** How many times a script is asked off the tab before the walk counts it as maybe still on. */
const TAKE_OFF_TRIES = 2;

/** Asks one of the server's scripts off the tab: until it is known to be, the walk does not go on (`sealed`). */
function takeOff(tab, identifier, tries = TAKE_OFF_TRIES) {
  (tab.unsealed ??= new Set()).add(identifier);
  const going = (async () => {
    for (let n = 0; n < tries && tab.unsealed.has(identifier); n++) {
      try {
        await cmd('Page.removeScriptToEvaluateOnNewDocument', { identifier });
      } catch (err) {
        // Not found: already off.
        if (!/not found/i.test(err.message)) continue;
      }
      tab.unsealed.delete(identifier);
    }
  })();
  tab.sealing = Promise.all([tab.sealing, going]);
}

/** Whether every script `seal` asked off the tab is off: each one not yet known to be is asked once more. */
export async function sealed(tab = walk) {
  if (!tab) return true;
  await tab.sealing;
  for (const identifier of [...(tab.unsealed ?? [])]) takeOff(tab, identifier, 1);
  await tab.sealing;
  return !tab.unsealed?.size;
}

/**
 * Resolves once the walk may act on the page: its scripts back on (`seal`). It also resolves when the walk was paused
 * again meanwhile, or the page shows a sign-in, with the scripts still off: the op waits for that pause as for any
 * other (control.js `clear`).
 */
export function fresh() {
  const tab = walk;
  if (!tab || (!tab.withdrawn && !tab.freshening)) return Promise.resolve();
  // One at a time, each looking afresh: one that started before another pause returns early. An op that comes while
  // one is under way waits for all of it, the scripts run in a page that started without them too.
  const run = (tab.freshening ?? Promise.resolve()).then(() => renew(tab));
  const settled = run.catch(() => undefined);
  tab.freshening = settled;
  void settled.then(() => { if (tab.freshening === settled) tab.freshening = null; });
  return run;
}

async function renew(tab) {
  if (walk !== tab || !tab.withdrawn) return;
  const seals = tab.seals;
  // A page that could not be read is no sign-in seen: the scripts go back on, or the walk would wait on them for good.
  if ((await signInNow()) === true || tab.seals !== seals) return;
  // Not cleared: the scripts stay off, and the op is refused; the next one tries again.
  const named = await cmd('Runtime.evaluate', { expression: `window.name = ''` }).catch(() => null);
  if (!named || named.exceptionDetails) throw fail('NotAllowed', 'the page could not be read after the sign-in');
  if (tab.seals !== seals || !(await scriptsOn(tab, seals))) return;
  tab.withdrawn = false;
  tab.secret = false;
  // A document that started with them off gets them now: written to run more than once (the server's persona session).
  // Only while it is still that document: one the tab moved on to since started with them on, or is a sign-in.
  const loader = tab.loader;
  if (!tab.clean?.delete(loader)) return;
  for (const script of tab.newDocument ?? []) {
    if (walk !== tab || tab.seals !== seals || tab.loader !== loader) return;
    await cmd('Runtime.evaluate', { expression: script.source }).catch(() => undefined);
  }
}

/** Puts the server's new-document scripts back on the tab: false, with none of them on, if a seal came meanwhile. */
async function scriptsOn(tab, seals) {
  for (const script of tab.newDocument ?? []) {
    // On already: put back before a later one failed.
    if (script.identifier) continue;
    const identifier = (await cmd('Page.addScriptToEvaluateOnNewDocument', { source: script.source }))?.identifier;
    // Sealed while this was on its way: `seal` took off the ones before it, this one goes now.
    if (tab.seals !== seals || walk !== tab) {
      if (identifier) takeOff(tab, identifier);
      return false;
    }
    script.identifier = identifier;
  }
  return true;
}

/**
 * Whether a filled field on the page may hold a password that a script could read (signin.js `lookInPage`): a password
 * field, or, on a walk whose server names no helpers and so runs its own code, any field that may hold one.
 */
const mayRead = (tab, seen) => seen?.filled === true || (tab?.named !== true && seen?.maybe === true);

/** Whether a password-like field on the page holds a value: no script runs then, until Continue lets a soft hold go. */
export const passwordIn = async () => mayRead(walk, await look());

/**
 * The world the server's page reads run in: one of their own, not the page's, nor the walk's lookout (whose binding
 * tells the person's input). Not a wall: code there shares the DOM, and can add a script element to the page's world
 * wherever the page's CSP lets it.
 */
const READER = 'impeccable-walk-read';
/**
 * The one read that needs the page's own world, from an older server that sends code: the consent rules it loads into
 * each document (`loadConsent`) keep their state there, and `readConsentState`, `consentSeen` and `markConsentSeen`
 * read it. A server that names helpers names those too, and `pageWorld` says where they run.
 */
const PAGE_WORLD = /__impeccableConsent/;

/**
 * What the walk's own reading of the top document sees (signin.js `lookInPage`), or null when it could not be read
 * (the document is between pages). Its world is made once a document.
 */
export async function look() {
  const tab = walk;
  if (!tab) return null;
  for (let tries = 0; tries < 2; tries++) {
    try {
      if (tab.lookout?.loader !== tab.loader) {
        const { executionContextId } = await cmd('Page.createIsolatedWorld', { frameId: tab.mainFrame, worldName: LOOKOUT });
        tab.lookout = { loader: tab.loader, context: executionContextId };
      }
      const { result, exceptionDetails } = await cmd('Runtime.evaluate', { expression: `(${lookInPage})()`, contextId: tab.lookout.context, returnByValue: true });
      if (!exceptionDetails && result?.value) return result.value;
    } catch { /* its world went with its document */ }
    tab.lookout = null;
  }
  return null;
}

/**
 * How long a cover stays without another: the person's own tab gets its fields back by itself, should the walk lose it
 * with one on.
 */
const COVER_MS = 2000;
/**
 * Every password, card and one-time-code field on the page drawn as a solid box (`coverSecrets`), in the walk's own
 * world, or taken off again: put on just before each picture, so none shows what one holds, typed or filled in by
 * Chrome. Put on, the time until which every part of it surely stays (`COVER_MS` from before the first was put on), or
 * 0 when it could not be; a picture not back by then may show a part whose cover came off by itself.
 */
async function cover(on) {
  const from = Date.now();
  return (await inLookout(`(${helpers.coverSecrets})(${on}, ${COVER_MS})`)) !== null && (await coverFrames(on)) ? from + COVER_MS : 0;
}
/** How long a still whose page could not be covered waits before it is tried once more, its world made again. */
const COVER_RETRY_MS = 150;

/**
 * The page's frames covered as its top document is, by the extension's own copy of `coverSecrets` run in each, the top
 * one too: the walk's own world reaches only the top document, its open shadow roots and its same-site frames, not a
 * closed root (which `chrome.dom` opens here) or another site's frame, such as a hosted card box. A frame not even that reaches (a page that failed to load, another extension's) is drawn as one solid box
 * by the frame around it (`boxFrames`); one inside it is under that box. Whether every frame was, the top one by this script.
 */
async function coverFrames(on) {
  const tabId = walk?.tabId;
  const frames = await chrome.webNavigation.getAllFrames({ tabId }).catch(() => null);
  const target = { tabId, allFrames: true };
  const ran = await chrome.scripting.executeScript({ target, injectImmediately: true, func: helpers.coverSecrets, args: [on, COVER_MS] }).catch(() => []);
  if (!on) return true;
  if (!frames) return false;
  // Then checked as drawn, in a run of its own right before the picture (`coverHolds`): a frame whose page put a field
  // back since, or whose fields a site's own style kept uncovered, counts as not covered.
  const held = await chrome.scripting.executeScript({ target, injectImmediately: true, func: helpers.coverHolds }).catch(() => []);
  const holds = new Set(held.filter((r) => r.result === 0).map((r) => r.frameId));
  const done = new Set(ran.filter((r) => typeof r.result === 'number' && holds.has(r.frameId)).map((r) => r.frameId));
  // The top document's closed roots are opened only by this script (`chrome.dom`): without it, no still. But for
  // Chrome's own error page (a load that failed), which takes no script and holds no page: the walk's own world covered it.
  if (frames.find((f) => f.frameId === 0)?.errorOccurred) done.add(0);
  if (!done.has(0)) return false;
  const missed = frames.filter((f) => f.frameId !== 0 && !done.has(f.frameId));
  if (!missed.length) return true;
  const at = new Map((await chrome.scripting.executeScript({ target, injectImmediately: true, func: frameIndex }).catch(() => [])).map((r) => [r.frameId, r.result]));
  for (const parent of new Set(missed.map((f) => f.parentFrameId))) {
    if (parent !== 0 && !done.has(parent)) continue;
    const children = frames.filter((f) => f.parentFrameId === parent);
    const covered = children.filter((f) => done.has(f.frameId)).map((f) => at.get(f.frameId)).filter(Number.isInteger);
    const told = await chrome.scripting.executeScript({ target: { tabId, frameIds: [parent] }, injectImmediately: true, func: boxFrames, args: [covered] }).catch(() => null);
    if (!(told?.[0]?.result >= children.length - covered.length)) return false;
  }
  return true;
}

/** Run by the extension in a frame: its place among the frames around it (`window.frames`), -1 at the top or unlisted. */
function frameIndex() {
  if (window === window.top) return -1;
  for (let at = 0; at < parent.length; at++) if (parent[at] === window) return at;
  return -1;
}

/**
 * Run by the extension in a frame: each frame in it, but those at the places `covered` (`frameIndex`), drawn as one
 * solid box by a rule added to the cover's own sheet in its root (`coverSecrets`), so it comes off with the cover; one
 * of this frame's own site is covered from here already. Through shadow roots, closed ones too (`chrome.dom`, as the
 * cover opens them). The box is black behind the frame too, and in the cover's own layer, so neither a transparent frame
 * nor a site's own `!important` rule shows through. How many frames it saw to.
 */
function boxFrames(covered) {
  const ours = (sheet) => { try { return sheet.cssRules[0]?.cssText.includes('--secret-cover') === true; } catch { return false; } };
  // Chrome opens only an HTML element's root, and throws on an SVG one.
  const shadow = (el) => {
    if (el.shadowRoot || (el.namespaceURI && el.namespaceURI !== 'http://www.w3.org/1999/xhtml')) return el.shadowRoot ?? null;
    try { return globalThis.chrome?.dom?.openOrClosedShadowRoot?.(el) ?? null; } catch { return null; }
  };
  let seen = 0;
  const visit = (root) => {
    for (const el of Array.from(root.querySelectorAll('*'))) {
      const own = shadow(el);
      if (own) visit(own);
      if (!['iframe', 'frame', 'object', 'embed'].includes(el.localName)) continue;
      let place = -1;
      for (let at = 0; at < window.length; at++) if (window[at] === el.contentWindow) place = at;
      if (covered.includes(place)) continue;
      let inner = null;
      try { inner = el.contentDocument ?? null; } catch { inner = null; }
      const sheet = root.adoptedStyleSheets.find(ours);
      if (!inner && !sheet) continue;
      seen += 1;
      if (inner) continue;
      const steps = [];
      for (let at = el; at && at.nodeType === 1; at = at.parentNode) steps.unshift(at.parentNode?.nodeType === 1 ? `${at.localName}:nth-child(${Array.prototype.indexOf.call(at.parentNode.children, at) + 1})` : at.localName);
      const selector = steps.join(' > ');
      if (!Array.from(sheet.cssRules).some((r) => r.cssText.includes(` ${selector} {`))) sheet.insertRule(`@layer secret-cover { ${selector} { --secret-cover: 1; filter: brightness(0) !important; background-color: #000 !important; } }`, sheet.cssRules.length);
    }
  };
  visit(document);
  return seen;
}
/** Stills being taken: the cover comes off only once none is, and no film keeps it on. */
let stills = 0;

/**
 * Run by the extension in a frame, for the one still of a sign-in page: what every field one types in holds drawn
 * blank, and a field already filled (typed, remembered, or filled in by Chrome, which shows a value no script reads) a
 * solid box, through shadow roots, closed ones too. Set on each field's own style as important, which no rule of the
 * site's, layered or not, outweighs, and in a sheet beside it for a field that comes or a style the page rewrites
 * meanwhile; its placeholder still shows. A field another world of this page already blanked (a frame's own run, and
 * the run of the page round it) is that one's to put back. `on` false puts each field's own style back, as it comes off
 * by itself after `forMs`. How many fields it saw.
 */
function blankFields(on, forMs) {
  const mark = '--still-blank';
  const typed = 'input:not([type="hidden" i], [type="checkbox" i], [type="radio" i], [type="submit" i], [type="button" i], [type="reset" i], [type="image" i], [type="file" i], [type="range" i], [type="color" i]), textarea, [contenteditable]:not([contenteditable="false" i])';
  const blanked = 'data-impeccable-still-blank';
  const text = { color: 'transparent', '-webkit-text-fill-color': 'transparent', 'text-shadow': 'none', 'caret-color': 'transparent' };
  const box = { filter: 'brightness(0)', 'box-shadow': 'inset 0 0 0 100vmax #000' };
  const css = (props) => Object.entries(props).map(([prop, value]) => `${prop}: ${value} !important;`).join(' ');
  const rules = [
    `:is(${typed}) { ${mark}: 1; ${css(text)} }`,
    // A placeholder is drawn in its own colour, never the field's: a pseudo-element no field's own style reaches.
    `:is(${typed})::placeholder { -webkit-text-fill-color: currentcolor !important; }`,
    `:is(${typed})[${blanked}="filled"] { ${css(box)} }`,
    `:is(${typed}):-webkit-autofill { ${css(box)} }`,
  ];
  // Each field's own style as it was, to put back: kept in this frame's world between the two runs.
  const kept = (globalThis[Symbol.for('still-blank-kept')] ??= new Map());
  const ours = (sheet) => { try { return sheet.cssRules[0]?.cssText.includes(mark) === true; } catch { return false; } };
  const shadow = (el) => {
    if (el.shadowRoot || (el.namespaceURI && el.namespaceURI !== 'http://www.w3.org/1999/xhtml')) return el.shadowRoot ?? null;
    try { return globalThis.chrome?.dom?.openOrClosedShadowRoot?.(el) ?? null; } catch { return null; }
  };
  const autofilled = (field) => { try { return field.matches(':-webkit-autofill'); } catch { return false; } };
  let seen = 0;
  const visit = (root, on, Made = CSSStyleSheet) => {
    const others = root.adoptedStyleSheets.filter((sheet) => !ours(sheet));
    if (on) {
      if (others.length === root.adoptedStyleSheets.length) {
        const sheet = new Made();
        for (const rule of rules) { try { sheet.insertRule(rule, sheet.cssRules.length); } catch { /* a selector this Chrome lacks */ } }
        root.adoptedStyleSheets = [...others, sheet];
      }
      for (const field of root.querySelectorAll(typed)) {
        seen += 1;
        if (!kept.has(field) && field.hasAttribute(blanked)) continue;
        const filled = field.isContentEditable ? field.textContent.trim() : field.value || autofilled(field);
        const props = filled ? { ...text, ...box } : text;
        const was = kept.get(field) ?? { styled: field.hasAttribute('style'), props: {} };
        field.setAttribute(blanked, filled ? 'filled' : '');
        for (const [prop, value] of Object.entries(props)) {
          if (!(prop in was.props)) was.props[prop] = [field.style.getPropertyValue(prop), field.style.getPropertyPriority(prop)];
          field.style.setProperty(prop, value, 'important');
        }
        kept.set(field, was);
      }
    } else if (others.length !== root.adoptedStyleSheets.length) root.adoptedStyleSheets = others;
    for (const el of root.querySelectorAll('*')) {
      const own = shadow(el);
      if (own) visit(own, on, Made);
      if (!['iframe', 'frame', 'object', 'embed'].includes(el.localName)) continue;
      // A frame of this one's site, as a frame Chrome gives no script of its own (`about:blank`) is: from here.
      let inner = null;
      try { inner = el.contentDocument ?? null; } catch { inner = null; }
      if (inner?.defaultView) visit(inner, on, inner.defaultView.CSSStyleSheet);
    }
  };
  const off = () => {
    visit(document, false);
    for (const [field, { styled, props }] of kept) {
      for (const [prop, [value, priority]] of Object.entries(props)) {
        if (value) field.style.setProperty(prop, value, priority);
        else field.style.removeProperty(prop);
      }
      if (!styled && field.getAttribute('style') === '') field.removeAttribute('style');
      field.removeAttribute(blanked);
    }
    kept.clear();
  };
  if (on) visit(document, true);
  else off();
  const timer = Symbol.for('still-blank');
  clearTimeout(globalThis[timer]);
  if (on && forMs) globalThis[timer] = setTimeout(off, forMs);
  return seen;
}

/**
 * Every frame's fields drawn blank for a picture (`blankFields`), or put back. Put on, the time until which it surely
 * stays, as `cover` says it; 0 when the page or a frame of a website could not be reached, and then no picture is
 * taken. A frame no script reaches (another extension's, a password manager's) is drawn as one solid box by the
 * picture's own cover (`coverFrames`), or the picture is not taken.
 */
async function blank(on) {
  const from = Date.now();
  const tabId = walk?.tabId;
  const frames = on ? await chrome.webNavigation.getAllFrames({ tabId }).catch(() => null) : [];
  const ran = await chrome.scripting.executeScript({ target: { tabId, allFrames: true }, injectImmediately: true, func: blankFields, args: [on, COVER_MS] }).catch(() => []);
  if (!on) return 0;
  const done = new Set(ran.filter((r) => typeof r.result === 'number').map((r) => r.frameId));
  return frames?.length && frames.every((f) => f.errorOccurred || done.has(f.frameId) || (f.frameId !== 0 && !/^https?:/i.test(f.url ?? ''))) ? from + COVER_MS : 0;
}

/**
 * The one still of a sign-in page, taken as the walk pauses there and before the person has it (control.js): as any
 * still is (`take`, the `screenshot` op, its `{ data, plain }`), with every field drawn blank as well, so neither what
 * the person types nor what Chrome filled in shows. Once a document: undefined after the first. Null when there is
 * nothing to picture (a sign-in host still loading, a 401) or it could not be taken safely, while `still()` holds (the
 * pause is the sign-in's).
 */
export async function signInStill(take, still) {
  const tab = walk;
  if (!tab || tab.signInStill === tab.loader) return undefined;
  // Marked before it is tried: one dropped (a frame too slow to blank, a move) is not tried again on this document.
  tab.signInStill = tab.loader;
  // The page it paused on, and none after it: a sign-in done, or a move, while the picture is under way drops it.
  const on = samePage();
  const seen = await look();
  if (!on() || !(seen?.password || seen?.filled) || !still()) return null;
  try {
    const blanked = await blank(true);
    if (Date.now() >= blanked || !on() || !still()) return null;
    const value = (await take())?.value;
    return typeof value?.data === 'string' && Date.now() < blanked && on() && still() ? value : null;
  } catch {
    return null;
  } finally {
    if (walk === tab) await blank(false);
  }
}

/** Whether the walked tab is still on the document and address it is on now: the check a sign-in's still is held to. */
export function samePage() {
  const tab = walk, loader = tab?.loader, url = tab?.url;
  return () => Boolean(tab) && walk === tab && tab.loader === loader && tab.url === url;
}

/** An expression in the walk's own world on the top document: `{ value }`, or null when it could not be run. */
async function inLookout(expression) {
  const tab = walk;
  if (!tab) return null;
  for (let tries = 0; tries < 2; tries++) {
    try {
      if (tab.lookout?.loader !== tab.loader) {
        const { executionContextId } = await cmd('Page.createIsolatedWorld', { frameId: tab.mainFrame, worldName: LOOKOUT });
        tab.lookout = { loader: tab.loader, context: executionContextId };
      }
      const { result, exceptionDetails } = await cmd('Runtime.evaluate', { expression, contextId: tab.lookout.context, returnByValue: true });
      if (!exceptionDetails) return { value: result?.value };
    } catch { /* its world went with its document */ }
    tab.lookout = null;
  }
  return null;
}

/**
 * The control a click at `at` would press, or the focused one a key would (`at` null), when pressing it sends
 * something: the same rule the server applies when a journey reads a control. Its words
 * approve, save, delete, send, pay, add, buy, order, book or follow (a plain link's go somewhere), it is a switch or a
 * toggle, Enter is in a text box, or it sends a form that does more than search. Runs in the walk's own world. Its name, or null.
 */
function submitsAt(at, enter, start) {
  const control = 'a, button, [role="button"], [role="link"], [role="tab"], [role="slider"], [role="switch"], [role="checkbox"], [role="radio"], [role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], [role="option"], [role="treeitem"], input:not([type="hidden"]), select, textarea, summary, label, [onclick], [tabindex]:not([tabindex="-1"])';
  const norm = (s) => s.toLowerCase().replace(/[^a-z0-9 ]+/g, ' ').replace(/\s+/g, ' ').trim();
  const changes = /\b(?:approve|reject|decline|deny|submit|save|delete|remove|send|pay|confirm|publish|archive|revoke|withdraw|transfer)\b|\bcancel [a-z]/;
  const shops = /\b(?:add|buy|order|checkout|book|post|like|follow|subscribe)\b/;
  // What can't be read here is asked about, never taken for harmless (cross-model read): a frame under the pointer, or
  // focus in another site's frame. A click starts from the very node Chrome hit (`start`, closed shadow roots included:
  // submitIn), never what the page's elementFromPoint stops at. Tags by name in either case (an XHTML page's are lower).
  const UNREAD = '\u0000unread';
  const tag = (e) => String(e?.localName ?? e?.tagName ?? '').toLowerCase();
  // Up through the composed tree: past a shadow root (open, closed or Chrome's own, as a button's) to its host, so a
  // press on an icon inside a component inside a form's button is that button's (cross-model read).
  const up = (e) => e?.parentElement ?? e?.getRootNode?.()?.host ?? null;
  const formOf = (e) => { if (e?.form) return e.form; for (let f = e; f; f = up(f)) if (tag(f) === 'form') return f; return null; };
  let el = start ? (start.nodeType === 1 ? start : up(start)) : (at ? document.elementFromPoint(at.x, at.y) : document.activeElement);
  for (; at && !start && el?.shadowRoot;) { const inner = el.shadowRoot.elementFromPoint(at.x, at.y); if (!inner || inner === el) break; el = inner; }
  if (at && el && ['iframe', 'frame', 'embed', 'object'].includes(tag(el))) return UNREAD;
  // A key goes to the control focus is on, through shadow roots and same-site frames, as signin.js `lookInPage` follows
  // it; in another site's frame it can't be named, as a button with none can't: the server asks about that one.
  for (; !at;) {
    if (el?.shadowRoot?.activeElement) { el = el.shadowRoot.activeElement; continue; }
    if (el && ['iframe', 'frame', 'object', 'embed'].includes(tag(el))) {
      let inner = null;
      try { inner = el.contentDocument; } catch { /* another origin's */ }
      if (!inner) return UNREAD;
      el = inner.activeElement;
      continue;
    }
    break;
  }
  while (el) {
    const tag = el.tagName.toLowerCase();
    const type = (el.getAttribute('type') ?? '').toLowerCase();
    const own = norm(`${el.innerText || el.textContent || ''}`);
    const said = [norm(el.getAttribute('aria-label') ?? ''), own.length <= 40 ? own : '', norm(el.getAttribute('title') ?? ''), tag === 'input' && /^(?:submit|button)$/.test(type) ? norm(el.value ?? '') : ''].filter((s) => s.length > 0);
    const link = tag === 'a' && el.getAttribute('href') !== null && !el.getAttribute('role');
    if (said.some((s) => changes.test(s) || (!link && shops.test(s)))) return said[0];
    if (el.getAttribute('role') === 'switch' || el.getAttribute('aria-pressed') !== null) return said[0] ?? 'the switch';
    const editable = el.getAttribute('contenteditable');
    if (enter && (tag === 'textarea' || (editable !== null && editable !== 'false'))) return said[0] ?? 'the text box';
    const form = formOf(el);
    if (form) {
      const method = (el.getAttribute('formmethod') ?? form.getAttribute('method') ?? '').toLowerCase();
      const reads = method === 'get' || method === 'dialog' || (!method && (form.getAttribute('role') === 'search' || !!form.querySelector('input[type="search"]')));
      const sends = tag === 'button' ? type === '' || type === 'submit' : tag === 'input' && (type === 'submit' || type === 'image' || (enter && !/^(?:button|reset|checkbox|radio|file|range|color)$/.test(type)));
      if (!reads && sends) return said[0] ?? 'the form’s submit button';
    }
    if (el.closest(control) === el) {
      // A control inside a component that is itself a switch (role="switch" on its host, a button in its shadow root)
      // presses the switch (cross-model read): asked about as one.
      for (let host = up(el); host; host = up(host)) {
        if (host.getAttribute?.('role') === 'switch' || host.getAttribute?.('aria-pressed') != null) return norm(host.getAttribute('aria-label') ?? '') || 'the switch';
      }
      break;
    }
    el = up(el);
  }
  return null;
}

/**
 * What a free walk asks the person before: the control a click, Enter or Space, or a typed new line would
 * press that sends something, unless the server marked it or has opened writes for a deed its plan approved. Its name, or null.
 * `around` runs the look (the badge hides for it).
 */
export async function submitIn(name, req, around = (look) => look()) {
  const tab = walk;
  if (!tab?.free || tab.writesOpen) return null;
  const clicks = name === 'mouse' && (req.action === 'click' || req.action === 'down');
  const keys = name === 'keyboard' && ((req.action === 'press' && ['Enter', ' ', 'Space'].includes(req.key)) || (req.action === 'type' && /[\r\n]/.test(String(req.text ?? ''))));
  if (!clicks && !keys) return null;
  const at = clicks ? (req.action === 'click' ? { x: Number(req.x), y: Number(req.y) } : { x: tab.mouse.x, y: tab.mouse.y }) : null;
  const enter = keys && req.key !== ' ' && req.key !== 'Space';
  // A click: from the node Chrome hits, inside closed shadow roots too (cross-model read), read in the walk's own world.
  // One it can't reach from there (in a frame) is asked about.
  const found = await around(() => (clicks ? clickedControl(tab, at) : inLookout(`(${submitsAt})(null, ${enter})`))).catch(() => null);
  // Unreadable, or a control it can't read into: asked about, as the person can see what it is.
  if (!found || found.value === '\u0000unread') return UNREADABLE;
  return typeof found.value === 'string' && found.value ? found.value : null;
}

/** `submitsAt` on the node Chrome hits at `at`, as the walk's own world sees it. */
async function clickedControl(tab, at) {
  const hit = await nodeAt(at.x, at.y);
  await inLookout('0');
  const { object } = await cmd('DOM.resolveNode', { backendNodeId: hit.backendNodeId, executionContextId: tab.lookout.context });
  try {
    const { result, exceptionDetails } = await cmd('Runtime.callFunctionOn', { objectId: object.objectId, functionDeclaration: `function () { return (${submitsAt})({ x: 0, y: 0 }, false, this); }`, returnByValue: true });
    return exceptionDetails ? null : { value: result?.value };
  } finally {
    await cmd('Runtime.releaseObject', { objectId: object.objectId }).catch(() => undefined);
  }
}

/** What `submitIn` names a press it can't read: control.js asks about it plainly. */
export const UNREADABLE = Symbol('unreadable');

/*
 * A native list (a `<select>` showing one option) opens a menu of Chrome's own, drawn outside the page: no picture the
 * persona sees shows it, and on a Mac a click or an arrow key opens it rather than changing the choice (measured: a
 * click and two ArrowDowns left a test app's "How did you hear about us?" on "Choose one"). So a click on one only
 * gives it focus, and an arrow key, Home or End on a focused one steps its choice the way Chrome does on Windows,
 * with the `input` and `change` a person's choice fires. Space and Enter, which only open the menu, do nothing there.
 */
/** The elements that hold a frame, by name in either case (an XHTML document names them in lower case: cross-model read). */
const FRAME_HOLDERS = ['IFRAME', 'FRAME', 'EMBED', 'OBJECT'];
const holdsFrame = (node) => FRAME_HOLDERS.includes(String(node?.nodeName ?? '').toUpperCase());

/**
 * Where the viewport is in the document, in CSS pixels: Chrome's hit test (DOM.getNodeForLocation) takes document
 * coordinates, where a mouse event takes viewport ones (measured on Chrome for Testing 158, a page scrolled 1000px).
 */
async function pageOffset() {
  const metrics = await cmd('Page.getLayoutMetrics');
  return { x: Number(metrics?.cssVisualViewport?.pageX) || 0, y: Number(metrics?.cssVisualViewport?.pageY) || 0 };
}
/** Chrome's hit test at viewport point (x, y). */
async function nodeAt(x, y) {
  await cmd('DOM.getDocument', { depth: 0 });
  const offset = await pageOffset();
  return cmd('DOM.getNodeForLocation', { x: Math.round(x + offset.x), y: Math.round(y + offset.y), includeUserAgentShadowDOM: true });
}

/**
 * Where a frame is now, by its frame id: one of this process by Chrome's frame tree, one in a process of its own by its
 * own target's frame tree (its security origin: a sandboxed frame's is opaque, whatever its address), never by the
 * address its element was opened on (a frame can move since). `'null'` for one that can't be named now.
 */
async function framesNow() {
  const origins = new Map();
  const note = (tree) => { origins.set(tree.frame.id, tree.frame.securityOrigin || webOrigin(tree.frame.url) || 'null'); for (const child of tree.childFrames ?? []) note(child); };
  note((await cmd('Page.getFrameTree')).frameTree);
  // A frame's own tree lists only the frames of its process (measured on Chrome for Testing 158): each in a process of
  // its own is read on its own target.
  for (const sessionId of walk?.frameTargets?.keys() ?? []) {
    try { note((await sendTo(walk.tabId, sessionId)('Page.getFrameTree')).frameTree); } catch { /* unread: 'null' */ }
  }
  return (frameId) => (frameId && origins.has(frameId) ? origins.get(frameId) : 'null');
}
/** The guarded target of a frame in a process of its own, by its frame id (its target id), else null. */
const sessionOfFrame = (frameId) => {
  for (const [sessionId, own] of walk?.frameTargets ?? []) if (own.targetId === frameId) return sessionId;
  return null;
};

/**
 * What is at (x, y) of the walked page, as Chrome itself hit-tests it (REN-3192): through closed shadow roots and CSS
 * transforms, down into frames of this process, and on into frames in processes of their own on their own targets, so
 * a frame on another site inside one on the walk's sites is seen (cross-model read). `off`: `null` when it is the page or
 * a frame on the walk's own sites, else the origin of the frame on another site it is in or over (`'null'` when that
 * can't be named now: refused). `node`: what Chrome hit at each level, so a press can be checked against it again just
 * before it is made.
 */
async function frameAt(x, y) {
  const originOf = await framesNow();
  const path = [];
  const off = await hitIn(cmd, await nodeAt(x, y), x, y, originOf, path);
  return { off, node: path.join('/') };
}
/** How deep frames in processes of their own are followed: one deeper is refused. */
const FRAME_DEPTH = 4;
/** `frameAt` at one level: `at` is what `to`'s document hit at its viewport point (x, y). */
async function hitIn(to, at, x, y, originOf, path) {
  path.push(at.backendNodeId);
  const here = originOf(at.frameId);
  if (!walk.allowed.includes(here)) return here;
  const { node } = await to('DOM.describeNode', { backendNodeId: at.backendNodeId });
  if (!holdsFrame(node)) return null;
  const inner = originOf(node.frameId);
  if (!walk.allowed.includes(inner)) return inner;
  // A frame of this process: Chrome's hit test already went into it, so this is its border or nothing drawn.
  const session = sessionOfFrame(node.frameId);
  if (!session) return null;
  if (path.length > FRAME_DEPTH) return 'null';
  // Measured on Chrome for Testing 158: a frame element's box is in its own document's viewport, and a frame's hit test
  // takes its document's coordinates. Only a frame drawn upright and unscaled is followed in; any other is refused.
  const q = (await to('DOM.getBoxModel', { backendNodeId: at.backendNodeId })).model.content;
  const sub = sendTo(walk.tabId, session);
  const metrics = await sub('Page.getLayoutMetrics');
  const [w, h] = [Number(metrics?.cssLayoutViewport?.clientWidth), Number(metrics?.cssLayoutViewport?.clientHeight)];
  const upright = q[1] === q[3] && q[5] === q[7] && q[0] === q[6] && q[2] === q[4];
  // A scrollbar takes some of the frame's box from its layout viewport: up to that much apart, no more.
  const unscaled = Math.abs(q[2] - q[0] - w) <= SCROLLBAR_PX && Math.abs(q[5] - q[1] - h) <= SCROLLBAR_PX;
  if (!upright || !unscaled) return 'null';
  const [ix, iy] = [x - q[0], y - q[1]];
  await sub('DOM.getDocument', { depth: 0 });
  const [sx, sy] = [Number(metrics?.cssVisualViewport?.pageX) || 0, Number(metrics?.cssVisualViewport?.pageY) || 0];
  const hit = await sub('DOM.getNodeForLocation', { x: Math.round(ix + sx), y: Math.round(iy + sy), includeUserAgentShadowDOM: true });
  return hitIn(sub, hit, ix, iy, originOf, path);
}
/** The widest scrollbar a frame's layout viewport leaves out of its box, in CSS pixels. */
const SCROLLBAR_PX = 20;

/**
 * Whether a key would go somewhere the walk can't see: the deepest element focus is on (through open shadow roots) holds
 * a closed shadow root, whose inside no page script can read (a card field, a frame), or is a frame not on the walk's
 * own sites now. Read through Chrome's own DOM, which sees closed roots. Unknown is hidden.
 */
async function focusHidden() {
  const tab = walk;
  let objectId = null;
  try {
    await inLookout('0');
    // Through open shadow roots and same-origin frames, as far as a page script can see (cross-model read).
    const deepest = `(() => { let el = document.activeElement; for (;;) {
      if (el && el.shadowRoot && el.shadowRoot.activeElement) { el = el.shadowRoot.activeElement; continue; }
      const tag = String(el?.localName ?? '').toLowerCase();
      if (['iframe', 'frame', 'object', 'embed'].includes(tag)) { let inner = null; try { inner = el.contentDocument; } catch { inner = null; } if (inner && inner.activeElement) { el = inner.activeElement; continue; } }
      return el; } })()`;
    ({ result: { objectId } } = await cmd('Runtime.evaluate', { expression: deepest, contextId: tab.lookout.context, returnByValue: false }));
    if (!objectId) return false;
    const { node } = await cmd('DOM.describeNode', { objectId, depth: 1, pierce: true });
    if ((node.shadowRoots ?? []).some((root) => root.shadowRootType === 'closed')) return true;
    if (holdsFrame(node)) return !walk.allowed.includes((await framesNow())(node.frameId));
    return false;
  } catch {
    return true;
  } finally {
    if (objectId) await cmd('Runtime.releaseObject', { objectId }).catch(() => undefined);
  }
}

function focusListAt(x, y) {
  const list = document.elementFromPoint(x, y)?.closest('select');
  if (!list || list.multiple || list.size > 1 || list.disabled) return false;
  list.focus();
  return true;
}
function stepList(key, change) {
  const list = document.activeElement;
  if (!(list instanceof HTMLSelectElement) || list.multiple || list.size > 1 || list.disabled) return false;
  if (key === 'Space' || key === ' ' || key === 'Enter') return true;
  const open = [...list.options].filter((o) => !o.disabled && !(o.parentElement instanceof HTMLOptGroupElement && o.parentElement.disabled));
  const at = open.indexOf(list.options[list.selectedIndex]);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, PageUp: 0, End: open.length - 1, PageDown: open.length - 1 }[key];
  if (to === undefined) return false;
  const pick = open[Math.max(0, Math.min(open.length - 1, to))];
  if (change && pick && !pick.selected) {
    pick.selected = true;
    list.dispatchEvent(new Event('input', { bubbles: true }));
    list.dispatchEvent(new Event('change', { bubbles: true }));
  }
  return true;
}

/**
 * The person pressed Continue at a sign-in on this page: its empty password field no longer pauses the walk while the
 * tab stays at this very address, query and fragment too, so a page routed by its hash is a new page (a page the
 * detector got wrong would pause it forever). A sign-in host and a 401 still do.
 */
export function letPast(on = true) { if (walk) walk.past = on && walk.url ? walk.url : null; }

/** Whether what {@link lookInPage} saw on the walked tab is a sign-in the walk pauses at. */
// A filled password field holds it past Continue; a field that may hold one (a server's own code could read it) until
// Continue, as a false alarm there must not hold a walk for the page's life.
const signInShows = (tab, seen) => isSignInPage(tab.url) || seen?.status === 401 || seen?.filled === true || ((signingIn(seen) || mayRead(tab, seen)) && (!tab.past || tab.past !== tab.url));

/** Whom to tell of a sign-in (control.js pauses the walk). Told synchronously, so the pause holds before anything else is done. */
let spotted = () => undefined;
export function onSignIn(listener) { spotted = listener; }

/** How often, and how far apart, a page between documents is read again before it counts as unreadable. */
const READS = 5;
const READ_GAP_MS = 100;

/**
 * Whether the walked tab is at a sign-in right now: by its address, or by what the page shows. Null when the page
 * could not be read, even after a few tries: nothing is taken of a page the walk cannot check.
 */
export async function signInNow() {
  for (let tries = 0; tries < READS; tries++) {
    if (!walk) return false;
    // Pushed off the tab (`lost`): nothing to read until the walk is back on it.
    if (walk.lost) return null;
    if (isSignInPage(walk.url)) return true;
    const seen = await look();
    if (seen) return signInShows(walk, seen);
    await sleep(READ_GAP_MS);
  }
  return null;
}

/** How long `open` waits for its page to answer before it says the tab is open anyway. */
const OPEN_MS = 8000;

/** The `open` under way, if one is: Stop or `close` (the socket going calls it) marks it, and it starts no walk. */
let opening = null;
export function stopOpening() { if (opening) opening.stopped = true; }

const navigationTimeout = (ms) => `Navigation timeout of ${ms} ms exceeded`;

/** The tab's page events from now on: `wait` resolves on the first one `match` accepts, one already seen included. */
function watch() {
  const seen = [];
  const waiting = new Set();
  const listener = (event) => {
    seen.push(event);
    for (const check of waiting) check(event);
  };
  walk.watchers.add(listener);
  const tab = walk;
  return {
    saw: (match) => seen.some(match),
    wait(match, ms, message) {
      if (seen.some(match)) return Promise.resolve();
      return within(new Promise((resolve) => {
        const check = (event) => { if (match(event)) { waiting.delete(check); resolve(); } };
        waiting.add(check);
      }), ms, message);
    },
    stop() { tab.watchers.delete(listener); },
  };
}

function setUrl(url) {
  if (!walk || walk.url === url) return;
  walk.url = url;
  // Another page: a sign-in on it pauses again.
  if (walk.past && walk.past !== url) walk.past = null;
  say({ event: 'url', url });
  escaped(url);
}

/** A document the top frame now has: one that started while the server's scripts were off gets them once (`renew`). */
function noteDocument(tab, { type, frame }) {
  if (tab.documents?.has(frame.loaderId)) return;
  (tab.documents ??= new Set()).add(frame.loaderId);
  // Kept whole by Chrome from before: it ran them then.
  if (tab.withdrawn && type !== 'BackForwardCacheRestore') (tab.clean ??= new Set()).add(frame.loaderId);
}

/** Fails closed: a walked tab seen off its site is no longer walked. The guard holds every request, so this is the net under it. */
function escaped(url) {
  if (!walk || stillHome(url, walk.allowed, walk.agent) || (heldAtSignIn && isSignInPage(url))) return;
  void endWalk({ event: 'stopped', by: 'guard', url: String(url).slice(0, 500) }, 'left-site');
}

chrome.debugger?.onEvent.addListener((source, method, params) => {
  if (!walk || source.tabId !== walk.tabId) return;
  // A frame's own target: answered as a frame's (`frameEvent`).
  if (source.sessionId) { frameEvent(source.sessionId, method, params); return; }
  if (method === 'Target.attachedToTarget') { void frameAttached(params); return; }
  // A frame's target gone (it moved to another process, or away): forgotten whole, so a frame now elsewhere is never
  // judged by where its old target was (cross-model read).
  if (method === 'Target.detachedFromTarget') { walk.frames?.delete(params.sessionId); walk.frameTargets?.delete(params.sessionId); return; }
  // Paused, the network is not heard: it stays on only so the service-worker bypass holds (`watchNetwork`).
  if (hush && method.startsWith('Network.')) return;
  // The tab as it was when the event came: one that shows the tab off its site ends the walk mid-way through.
  const watchers = walk.watchers;
  const tell = (event) => { for (const listener of watchers) listener(event); };
  for (const hook of hooks.event) hook(method, params);
  switch (method) {
    case 'Fetch.requestPaused': {
      const tab = walk;
      // Decided as it arrives, before anything below can pause the walk: a write that came with the cause of a pause is not the person's.
      const holds = holding(tab, Date.now());
      const atSignIn = driver.by === 'sign-in';
      // Whether the walk was already held at a sign-in when this was asked: only then is it the person's (or the
      // page's), never the walk's own doing, and only then may it reach a sign-in page.
      const signIn = heldAtSignIn && isSignInPage(params.request?.url) ? [new URL(params.request.url).origin] : [];
      const top = params.resourceType === 'Document' && params.frameId === tab.mainFrame;
      // A frame's page, before it loads: its host joins what the network rules hold (net-hold.js ELSEWHERE_OUT), so a
      // shared worker it starts never runs ahead of them. Its request waits for that; one the rules can't take ends the walk.
      const ready = params.resourceType === 'Document' && !top ? frameLoads(tab, params.request?.url) : Promise.resolve();
      // A consent page, while the person's own agent has the tab or is paused at a sign-in: refused as a site it may
      // not be on. The person may, once they take the tab over.
      const consent = tab.agent && top && driver.by !== 'takeover' && isConsentPage(params.request?.url);
      const allowed = consent ? [] : signIn.length ? [...tab.allowed, ...signIn] : tab.allowed;
      // A free walk's page may write to any origin but our own pages (guard.js `verdict`), from its own site: never a form
      // the top of the page sends off the site, nor anything on another site the person let it go to, where it only looks.
      const writable = [...tab.writable, ...signIn, ...(tab.free && !top && !lookOnly() ? [webOrigin(params.request?.url)] : [])];
      // A sign-in page asked for: paused before the guard answers, whatever it answers; unless the person is the one
      // signing in.
      if (!heldAtSignIn && top && isSignInPage(params.request?.url)) spotted();
      // Another site, on a walk of the person's own tab: held until the person says whether it may go there.
      // A form sent to it is never asked about; a question that fails leaves the move refused.
      const asking = top && tab.adopted && !heldAtSignIn && reads(params) && !onSite(params.request?.url, allowed) ? mayGo(params.request.url).catch(() => false) : ready;
      // Not once the walk is ending: a frame's page whose host the rules couldn't take never loads (cross-model read).
      void asking.then(() => (walk !== tab || tab.ending ? undefined : held(sendTo(tab.tabId), params, tab.mainFrame, allowed, writable, (url) => {
        for (const listener of tab.watchers) listener({ kind: 'refused', url });
        say({ event: 'blocked', what: 'navigation', url });
      }, holds, tab.agent).then((became) => {
        if (became === 'refused' && !reads(params)) tab.refusedWrites = (tab.refusedWrites ?? 0) + 1;
        if (became === 'held') {
          tab.heldWrites = (tab.heldWrites ?? 0) + 1;
          if (atSignIn) for (const hook of hooks.withheld) hook();
          // For whoever debugs a walk in this worker's console: what was held, never its path (a path can carry a token).
          let host = '?';
          try { host = new URL(params.request.url).host; } catch { /* no address to name */ }
          console.info('walk held a write', params.request?.method, host, params.resourceType);
        }
        // A request that never went out never finishes either: it is not something the network is busy with.
        if (became === 'continued' || !params.networkId || !tab.inflight.delete(params.networkId)) return;
        if (tab.inflight.size === 0) tab.quietSince = Date.now();
      })));
      break;
    }
    case 'Runtime.bindingCalled':
      // The walk sends no input while paused: a press or key then, not one of its own still being answered, is the person's.
      if (params.name === FELT && driver.by === 'sign-in' && ownInput.busy === 0 && Date.now() - ownInput.at > OWN_INPUT_MS) {
        touched = Date.now();
        // The network rules follow both ways: down now, up again as the window lapses (net-hold.js).
        void heldMayChange();
        setTimeout(() => void heldMayChange(), INPUT_WINDOW_MS + 1);
      }
      break;
    case 'Runtime.executionContextCreated': {
      const ctx = params?.context;
      const extOrigin = typeof chrome?.runtime?.id === 'string' ? `chrome-extension://${chrome.runtime.id}` : null;
      if (ctx && Number.isInteger(ctx.id) && extOrigin && ctx.origin === extOrigin && ctx.auxData?.type === 'isolated' && typeof ctx.auxData?.frameId === 'string') {
        let ids = (walk.extContexts ??= new Map()).get(ctx.auxData.frameId);
        if (!ids) { ids = new Set(); walk.extContexts.set(ctx.auxData.frameId, ids); }
        ids.add(ctx.id);
      }
      break;
    }
    case 'Runtime.executionContextDestroyed': {
      const deadId = params?.executionContextId;
      if (walk.extContexts && Number.isInteger(deadId)) {
        for (const [fid, ids] of walk.extContexts) {
          ids.delete(deadId);
          if (ids.size === 0) walk.extContexts.delete(fid);
        }
      }
      break;
    }
    case 'Runtime.executionContextsCleared':
      walk.extContexts?.clear();
      break;
    case 'Page.fileChooserOpened':
      // Intercepted, so no picker opened; nothing answers it, so the page gets no file.
      say({ event: 'blocked', what: 'file-picker' });
      break;
    case 'Page.downloadWillBegin':
      say({ event: 'blocked', what: 'download', url: String(params.url).slice(0, 500) });
      void refuseDownload(params.url).then((refused) => { if (!refused) note('download-kept'); });
      break;
    case 'Page.windowOpen': {
      // A popup's page, as soon as the walk hears of it: what its workers start is held too (cross-model read). Chrome
      // gives no way to hold a popup before it loads (guard.js threat note), so this narrows that moment, no more.
      void frameLoads(walk, params.url);
      const seen = popups.announce(params.url);
      if (seen !== null) closePopup(seen.id, params.url, addressOf(seen) !== undefined);
      break;
    }
    case 'Page.frameNavigated':
      if (params.frame.parentId) break;
      walk.mainFrame = params.frame.id;
      walk.loader = params.frame.loaderId;
      noteDocument(walk, params);
      // What the page before was still loading went with it, and Chrome does not always say so: only what the new
      // document asked for is the network being busy.
      for (const [id, loader] of walk.inflight) if (loader !== params.frame.loaderId) walk.inflight.delete(id);
      if (walk.inflight.size === 0) walk.quietSince = Date.now();
      setUrl(params.frame.url + (params.frame.urlFragment ?? ''));
      tell({ kind: 'navigated', type: params.type, loaderId: params.frame.loaderId });
      break;
    case 'Page.navigatedWithinDocument':
      if (params.frameId !== walk.mainFrame) break;
      setUrl(params.url);
      tell({ kind: 'within' });
      break;
    case 'Page.lifecycleEvent':
      if (params.frameId === walk.mainFrame) tell({ kind: 'lifecycle', name: params.name, loaderId: params.loaderId });
      break;
    case 'Network.requestWillBeSent':
      walk.inflight.set(params.requestId, params.loaderId);
      break;
    case 'Network.responseReceived':
      if (params.type === 'Document' && params.frameId === walk.mainFrame) {
        walk.statuses.set(params.loaderId, params.response.status);
        if (asksForPassword(params.response)) spotted();
      }
      break;
    case 'Network.loadingFinished':
    case 'Network.loadingFailed':
      walk.inflight.delete(params.requestId);
      if (walk.inflight.size === 0) walk.quietSince = Date.now();
      break;
    case 'Page.javascriptDialogOpening':
      // A native dialog holds every later command on the tab until it is answered. Dismissed, never accepted.
      chrome.debugger.sendCommand({ tabId: walk.tabId }, 'Page.handleJavaScriptDialog', { accept: false }).catch(() => undefined);
      say({ event: 'dialog', type: params.type, message: String(params.message).slice(0, 200) });
      break;
  }
});

chrome.debugger?.onDetach.addListener((source, reason) => {
  if (!walk || source.tabId !== walk.tabId) return;
  // Chrome says `target_closed` of a tab that is still open, too: another extension put a frame of its own in the page
  // (a password manager's "Save login?" after a sign-in), and no extension's debugger may stay on a page that has one.
  // Only the tab's own going ends the walk (`onRemoved`, or a tab no longer there when the walk tries to come back).
  if (reason === 'target_closed') void lost(walk);
  else gone(walk, reason);
});

/** The walk is over because its debugger is: the other end is told why. */
function gone(tab, reason) {
  if (walk !== tab) return;
  walk = null;
  say({ event: 'detached', reason, writes: writesOf(tab) });
  void letGo(tab, reason);
  void unstick(tab, reason);
}

chrome.tabs.onRemoved.addListener((tabId) => { if (walk?.tabId === tabId) gone(walk, 'target_closed'); });
// A tab Chrome swapped for another (a prerendered page taking its place): the walk follows it to the new one.
chrome.tabs.onReplaced.addListener((added, removed) => {
  if (walk?.tabId !== removed) return;
  walk.tabId = added;
  void lost(walk);
});

/** How often a walk pushed off its tab tries to get back on, while the tab is there. */
const REGAIN_MS = 500;

/**
 * The debugger was pushed off a tab that is still open. The walk keeps it, and gets back on as soon as Chrome lets it
 * (once the other extension's frame is gone); the other end hears nothing of it meanwhile. A pause holds every op;
 * a walk that is walking has its commands refused until then.
 */
async function lost(tab) {
  tab.lost = true;
  tab.lookout = null;
  tab.reader = null;
  // Its frames' targets went with the debugger: judged afresh when it comes back, never by where they were (cross-model read).
  tab.frames?.clear();
  tab.frameTargets?.clear();
  // Gone with the debugger that added them, as are any `seal` asked off.
  for (const script of tab.newDocument ?? []) script.identifier = null;
  tab.unsealed = new Set();
  if (tab.regaining) return;
  tab.regaining = true;
  try {
    while (walk === tab && tab.lost && !(await regain(tab))) await sleep(REGAIN_MS);
  } finally {
    tab.regaining = false;
  }
}

/** Gets the debugger back on the walked tab, if it was pushed off: resolves to whether the walk has its tab now. */
export async function regain(tab = walk) {
  if (!tab || walk !== tab) return false;
  if (!tab.lost) return true;
  tab.attaching ??= (async () => {
    if (!(await chrome.tabs.get(tab.tabId).catch(() => null))) { gone(tab, 'target_closed'); return false; }
    try {
      await chrome.debugger.attach({ tabId: tab.tabId }, '1.3');
    } catch {
      // A refused attach can leave this extension's half of one behind ("Another debugger is already attached" on
      // every try after): let go of it, so the next try starts clean.
      await chrome.debugger.detach({ tabId: tab.tabId }).catch(() => undefined);
      return false;
    }
    if (walk !== tab) { await chrome.debugger.detach({ tabId: tab.tabId }).catch(() => undefined); return false; }
    try {
      // `lost` holds until the guard is back and the page checked (cross-model read): no op reads or acts in between.
      await rearm(tab);
      if (walk === tab) tab.lost = false;
    } catch {
      // Chrome can let the debugger on and still refuse it the page while the other extension's frame is there
      // ("Cannot access a chrome-extension:// URL of different extension"): off again, and `lost` tries again.
      if (walk === tab) { tab.lost = true; await chrome.debugger.detach({ tabId: tab.tabId }).catch(() => undefined); }
      return false;
    }
    return walk === tab && !tab.lost;
  })().finally(() => { tab.attaching = null; });
  return tab.attaching;
}

/**
 * A new debugger starts with nothing on: the guard first, then what the walk had set up on the tab. The tab is checked
 * against its site afresh, as the guard was off meanwhile.
 */
async function rearm(tab) {
  // Which frame is the top one before anything is held: a request the hold judges meanwhile is never taken for a
  // frame's (cross-model read: the tab may have been replaced while the debugger was off).
  const { frameTree: first } = await cmd('Page.getFrameTree');
  tab.mainFrame = first.frame.id;
  tab.loader = first.frame.loaderId;
  await arm(cmd);
  await cmd('Page.enable');
  await watchNetwork();
  await cmd('Page.setLifecycleEventsEnabled', { enabled: true });
  const { frameTree } = await cmd('Page.getFrameTree');
  // Where the tab went while the debugger was off is checked first: a page off the walk's sites ends it before any
  // script of the walk's goes into it (cross-model read).
  const at = frameTree.frame.url + (frameTree.frame.urlFragment ?? '');
  escaped(at);
  if (walk !== tab) return;
  tab.mainFrame = frameTree.frame.id;
  tab.loader = frameTree.frame.loaderId;
  // Frames already there (they may have come while the debugger was off): their hosts are held from now (cross-model read).
  noteFrames(tab, frameTree);
  if (tab.sized) await sizeTo(tab.sized);
  if (tab.metrics) await cmd('Emulation.setDeviceMetricsOverride', tab.metrics);
  // Not while a sign-in pause or a take-over has them off (`seal`): they go back on before the walk's next op.
  if (!tab.withdrawn) await scriptsOn(tab, tab.seals);
  for (const hook of hooks.opened) await hook(tab, true);
  setUrl(at);
}

/**
 * A sized tab whose debugger left without clearing (Cancel on Chrome's bar) keeps its phone or tablet size until it
 * reloads: Chrome drops the touch and the user agent with the debugger, not the size. One moment's debugger sets the
 * size and clears it, which gives the tab its own back. Not a tab that closed, nor one another debugger took.
 */
async function unstick(tab, reason) {
  if (!tab.sized || reason === 'target_closed' || reason === 'replaced_with_devtools') return;
  await giveBack(tab.tabId, tab.sized);
}

/**
 * Gives a tab sized as `device` its own size, touch and user agent back, from a debugger of its own: one attached for
 * the moment, or the one a worker Chrome ended left attached. Nothing for a tab that is gone.
 */
async function giveBack(tabId, device) {
  const target = { tabId };
  let attached = false;
  try { await chrome.debugger.attach(target, '1.3'); attached = true; } catch { /* still ours from before, or gone */ }
  try {
    const { width, height } = DEVICES[device];
    await chrome.debugger.sendCommand(target, 'Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: true });
    await chrome.debugger.sendCommand(target, 'Emulation.clearDeviceMetricsOverride');
    await chrome.debugger.sendCommand(target, 'Emulation.setTouchEmulationEnabled', { enabled: false });
    await chrome.debugger.sendCommand(target, 'Emulation.setUserAgentOverride', { userAgent: '' });
  } catch { if (!attached) return; }
  await chrome.debugger.detach(target).catch(() => undefined);
  await chrome.storage.session.remove('sizedTab').catch(() => undefined);
}

// A worker that starts finds no journey under way: a tab the last one sized and never gave back is given back now.
void chrome.storage.session.get('sizedTab').then(({ sizedTab } = {}) => {
  if (Number.isInteger(sizedTab?.tabId) && Object.hasOwn(DEVICES, sizedTab.device) && walk?.tabId !== sizedTab.tabId) return giveBack(sizedTab.tabId, sizedTab.device);
}).catch(() => undefined);

/** Which new tabs are the walked tab's (guard.js). */
const popups = popupWatch();

/** Popups told and not yet closed: each with the timer that closes it if Chrome never says it started. */
const doomed = new Map();
const POPUP_GRACE_MS = 1000;

function removePopup(tabId) {
  clearTimeout(doomed.get(tabId));
  doomed.delete(tabId);
  const walked = walk?.tabId;
  void (async () => {
    // A popup that took the front of the walked tab's window gives it back: the person is watching the walk.
    const popup = await chrome.tabs.get(tabId).catch(() => null);
    const home = walked === undefined ? null : await chrome.tabs.get(walked).catch(() => null);
    await chrome.tabs.remove(tabId).catch(() => undefined);
    if (popup?.active && home && popup.windowId === home.windowId) await chrome.tabs.update(walked, { active: true }).catch(() => undefined);
  })();
}

const addressOf = (tab) => [tab.pendingUrl, tab.url].find((url) => url && url !== 'about:blank');

/**
 * A tab the walked tab opened is closed at once when it is already going somewhere, and otherwise the moment it starts
 * to. Not before that: where something holds a new tab before it runs (a debugger that waits on popups does), closing
 * it then leaves the page that called `window.open` waiting on it for good. The engine is told its address (`popup`),
 * and that it was stopped.
 */
function closePopup(tabId, url, started) {
  if (started) removePopup(tabId);
  else doomed.set(tabId, setTimeout(() => removePopup(tabId), POPUP_GRACE_MS));
  say({ event: 'popup', url });
  say({ event: 'blocked', what: 'popup', url: String(url).slice(0, 500) });
}

chrome.tabs.onCreated.addListener((tab) => {
  if (!walk || tab.id === walk.tabId) return;
  const url = popups.created(tab, walk.tabId);
  if (url !== null) closePopup(tab.id, url, addressOf(tab) !== undefined);
});
// Chrome's own word for where the walked tab is, beside the debugger's: the net under the guard does not rest on one.
chrome.tabs.onUpdated.addListener((tabId, change) => {
  if (doomed.has(tabId) && (change.status || change.url)) removePopup(tabId);
  if (walk && tabId === walk.tabId && change.url) escaped(change.url);
});

/** The network has been quiet for `idleTime`, or the wait ran out. */
async function idle(idleTime, timeout) {
  const end = Date.now() + timeout;
  for (;;) {
    if (!walk) throw fail('OutingClosed', 'the tab is gone');
    const quiet = walk.inflight.size === 0 ? Date.now() - walk.quietSince : 0;
    if (quiet >= idleTime) return;
    if (Date.now() >= end) throw fail('TimeoutError', `Timeout of ${timeout} ms exceeded waiting for the network to go quiet`);
    await sleep(Math.max(10, Math.min(50, idleTime - quiet)));
  }
}

/** The consent rules this extension carries (`consent-rules.js`), read from its own package once. */
let consentScript = null;
function consentRules() {
  consentScript ??= fetch(chrome.runtime.getURL('walks/consent-rules.js')).then((res) => (res.ok ? res.text() : Promise.reject(new Error(String(res.status)))));
  return consentScript.catch(() => { consentScript = null; throw fail('Error', 'the consent rules could not be read'); });
}

/**
 * What a server's `evaluate` (or, `onNew`, `evaluateOnNewDocument`) runs: one of this extension's page helpers for that
 * op, by name, called with its arguments, or the consent rules it carries (`loadConsent`, whose address argument is
 * never loaded). A helper that types or reads a field always gets its `noSecrets` argument, whatever the server sent, so
 * no password, card or one-time-code field is typed into or read, as `type` refuses. Code from the server only on a walk
 * whose server named no helpers (an older one): its function's source, or an expression.
 */
async function serverExpression({ helper, fn, args, undef }, onNew = false) {
  if (helper !== undefined) {
    if (newDocument.includes(helper) !== onNew || (helper !== 'loadConsent' && !Object.hasOwn(helpers, helper))) throw fail('NotSupported', `this extension has no page helper named ${String(helper).slice(0, 80)} for this`);
    if (helper === 'loadConsent') return consentRules();
    const given = Array.isArray(args) ? args : [];
    const at = Object.hasOwn(noSecrets, helper) ? noSecrets[helper] : -1;
    const sent = at < 0 ? given : [...Array.from({ length: at }, (_, i) => (i < given.length ? given[i] : null)), true];
    return expression({ fn: String(helpers[helper]), args: sent, undef: undef?.filter((i) => i !== at) });
  }
  if (walk?.named) throw fail('NotAllowed', 'a journey runs only the page helpers this extension carries');
  return expression({ fn, args, undef });
}

/** A function's source called with its arguments, or an expression as it is. */
function expression({ fn, args, undef }) {
  if (!Array.isArray(args)) return fn;
  return `(${fn}\n)(${args.map((arg, i) => (undef?.includes(i) ? 'undefined' : JSON.stringify(arg))).join(',')})`;
}

/* ------------------------------ what a screen reader hears ------------------------------ */

/** Frames read with the page's own tree, nested ones too: each costs two more reads. */
const FRAMES_MAX = 5;
/** Fields checked for a secret one: past it, every field's value and the text inside it are left out. */
const FIELDS_CHECKED = 200;
const FIELD_ROLES = new Set(['textbox', 'searchbox', 'combobox', 'checkbox', 'radio', 'switch', 'slider', 'spinbutton', 'listbox', 'Date', 'DateTime', 'date', 'datetime']);
const TEXT_FIELD_ROLES = new Set(['textbox', 'searchbox', 'combobox', 'spinbutton', 'listbox', 'Date', 'DateTime', 'date', 'datetime']);
const ROOT_ROLES = new Set(['RootWebArea', 'WebArea']);
const NON_TEXT_INPUT = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|time)$/;
const SECRET_MARKERS = new Set(['data-impeccable-secret-field', 'data-impeccable-secret-maybe']);
/** Normalize fullwidth forms, Latin diacritics (without decomposing CJK/Hangul), camelCase, acronyms (`CCNumber` -> `CC Number`), digit boundaries (`otp1` -> `otp 1`), and punctuation before matching secret identifiers (REN-3303, Round 9 P1-2, Round 20 P1-1, Round 21 P1-2). */
function normalizeSecretText(s) {
  return String(s ?? '')
    .normalize('NFKC')
    .replace(/[\u00C0-\u024F\u1E00-\u1EFF]/g, (c) => c.normalize('NFD').replace(/[\u0300-\u036f]/g, ''))
    .replace(/(?<![\p{L}\p{N}])(?:[a-zA-Z0-9]\.){2,}[a-zA-Z0-9]?\.?(?![\p{L}\p{N}])/gu, (m) => m.replace(/\./g, ''))
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2')
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/([a-zA-Z])(\d)/g, '$1 $2')
    .replace(/(\d)([a-zA-Z])/g, '$1 $2')
    .replace(/#/g, ' # ')
    .replace(/[^\p{L}\p{N}#]+/gu, ' ')
    .trim();
}
/**
 * Broad name heuristic for unmarked password, payment card, PIN and one-time/verification code fields.
 * Covers English, major Western European Latin-script checkout/auth vocabularies (DE/ES/FR/IT/PT/NL via Latin diacritic folding),
 * and common CJK/Cyrillic/Arabic auth & card terms; explicit `type="password"`, `autocomplete="cc-*|*-password|one-time-code"`,
 * and `data-impeccable-secret-field` markers remain language-independent across all locales (REN-3303, Round 20 P1-1, Round 21 P1-2, Round 22 P2-5).
 * Passive card-mention phrases sit at the end so `STRONG_SECRET_DESC` (used for contextual descriptions on unambiguous ordinary fields)
 * still catches every explicit secret instruction (verification code, PIN, card number, password, CVV, etc.) while allowing passive billing guidance (Round 22 P1-3).
 */
const SECRET_NAME = /passw|\bpass\s+word\b|pwd|\bpass\s*code\b|\bpass\s*phrase\b|\b(?:passwort|kennwort|contrasena|clave\s+de\s+acceso|mot\s+de\s+passe|palavra\s*passe|wachtwoord|geheimzahl)\b|\b(?:kartennummer|kreditkartennummer|sicherheitscode|prufziffer|ablaufdatum|gultig\s+bis|bestatigungscode|code\s+(?:zur|fur)\s+(?:bestatigung|verifizierung|anmeldung|authentifizierung)|numero\s+de\s+tarjeta|codigo\s+(?:de\s+(?:seguridad|verificacion|confirmacion|acceso|autenticacion|inicio\s+de\s+sesion)|para\s+(?:verificar|confirmar|autenticar))|fecha\s+de\s+(?:caducidad|vencimiento|expiracion)|numero\s+de\s+carte|code\s+(?:de\s+(?:securite|verification|confirmation|connexion|validation|acces)|d\s*(?:authentification|acces|activation))|cryptogramme|date\s+d\s*expiration|numero\s+(?:di\s+|della\s+)?carta|codice\s+di\s+(?:sicurezza|verifica|conferma|accesso|autenticazione)|data\s+di\s+scadenza|numero\s+do\s+cartao|codigo\s+de\s+(?:seguranca|verificacao|confirmacao|acesso|autenticacao)|data\s+de\s+validade|kaartnummer|vervaldatum|beveiligingscode|verificatiecode|bevestigingscode|toegangscode)\b|\b(?:card|cc)\s+(?:(?:num(?:ber)?|no|digits?|account(?:\s+(?:num(?:ber)?|no))?|exp(?:ir(?:es|y|ation))?|code|sec(?:urity)?|verif(?:y|ication)(?:\s+(?:num(?:ber)?|code|value|digits?))?|id(?:entification)?(?:\s+(?:num(?:ber)?|code|no))?|cvv2?|cvc2?|pin|holder|owner(?:\s+name)?)\b|#)|\b(?:card|cc)(?:num(?:ber)?|no|digits?|account(?:num(?:ber)?)?|exp(?:ir(?:es|y|ation))?|code|sec(?:urity)?|verif(?:y|ication)|cvv2?|cvc2?|pin|holder|owner(?:name)?)\b|\bprimary\s+account\s+num(?:ber)?\b|\bpersonal\s+id(?:entification)?\s*(?:(?:num(?:ber)?|no)\b|#)|\b(?:cid|pan)\b|\b(?:num(?:ber)?|name|holder|owner(?:\s+name)?|digits?|code|sec(?:urity)?\s*code|expir(?:es|y|ation)(?:\s*date)?)\s+on\s+(?:the\s+)?(?:your\s+)?(?:credit\s+|debit\s+|payment\s+)?card\b|\b(?:cvv2?|cvc2?|csc|cvn)\b|\b(?:c\s+v\s+[vcn](?:\s*2)?|c\s+s\s+c|o\s+t\s+p|s\s+s\s+n|m\s+f\s+a|t\s+o\s+t\s+p|p\s+i\s+n|c\s+i\s+d|p\s+a\s+n|2\s+f\s+a)\b|\b(?:valid|good)\s+(?:thru|through)\b|\bexp(?:ir(?:es|y|ation))?\s*(?:date|month|year|mm|yy|yyyy)\b|^exp(?:ir(?:es|y|ation))?(?:\s+(?:optional|required|date|month|year|mm|yy|yyyy|on))*$|^mm\s*yy(?:yy)?$|\b(?:verif(?:y|ication)|security|secure|3\s*d\s*s?(?:\s+secure)?|authenticator|recovery|backup|one\s*time|single\s*use|one\s*use|two\s*factor|2\s*fa|mfa|totp|otp|auth(?:enticat(?:e|ion)|oriz(?:e|ation))?|log\s*in|sign\s*in|confirm(?:ation)?|activation|validation|challenge|sms|text\s+message|e\s*mail|temp(?:orary)?|access|unlock|reset|transaction|pin)\s*(?:code|num(?:ber)?|token|key|digits?|pin)\b|\b(?:two|2|multi|second)\s*(?:step|factor)\s*(?:verif(?:y|ication)|auth(?:enticat(?:e|ion)|oriz(?:e|ation))?|code|log\s*in|sign\s+in|check|challenge)\b|\b(?:two|2|multi|second)\s*factor\b|\bcode\s+(?:sent\s+(?:by|via|to)\s+(?:(?:your|the)\s+)?(?:sms|text|phone|mobile|e\s*mail|mail|inbox|device|app|number|authenticator|account)|from\s+(?:(?:your|the)\s+)?(?:sms|text|phone|e\s*mail|mail|inbox|authenticator|app|device)|we\s+(?:just\s+)?sent|you\s+received|to\s+(?:confirm|verify|sign\s+in|log\s+in|continue|authenticate|authorize|unlock)|for\s+(?:(?:the|your|this|my)\s+)?(?:verif(?:y|ication)|auth(?:entication|enticator|orization)?|confirm(?:ation)?|activation|validation|challenge|security|log\s*in|sign\s+in|signin|2\s*fa|mfa|two\s*(?:step|factor)|access|unlock|reset|recovery|account|payment|transaction|checkout|identity|device|session))\b|\b(?:pin|passcode|otp|token)\s+for\s+(?:(?:the|your|this|my)\s+)?(?:verif(?:y|ication)|auth(?:entication|enticator)?|confirm(?:ation)?|security|login|log\s+in|sign\s+in|access|unlock)\b|\b(?:secret|private|api|access|recovery|backup|encryption|signing)\s*(?:key|token|phrase)\b|\b(?:social\s+security(?:\s+(?:(?:num(?:ber)?|no)\b|#))?|ssn)\b|\b(?:\d+|four|five|six|seven|eight|nine|ten)\s*digit\s*(?:code|pin|otp|token)\b|\bauthenticator\b|\b(?:mpin|tpin|epin|ipin)\b|\b(?:security|card|atm|debit|credit|bank(?:ing)?|upi|transaction|wire|payout|account|user|pass|unlock|access|wallet|payment|login|sign\s+in|confirm(?:ation)?|re\s*enter|re\s*type|repeat|verify|verification|change|set|create|choose|reset|new|current|old|temp(?:orary)?|recovery|backup|personal|app|device|phone|sim|sms|e\s*mail|mfa|2\s*fa|two\s*factor|one\s*time|verif(?:y|ication)|auth(?:enticator)?|transfer|withdraw(?:al)?|checkout|billing|funding|enter|type|input|my|your|(?:\d+|four|five|six|seven|eight)\s*digit)\s+(?:(?:the|your|this|a)\s+)?pin\b|\bpin\s+(?:(?:code|num(?:ber)?|no|entry|field|input|value|digits?|required|needed|confirm(?:ation)?|verif(?:y|ication)|repeat|again|re\s*enter|re\s*type|check|match)\b|#|for\s+(?:(?:this|your|the|my|a)\s+)?(?:card|account|wallet|device|app|sim|bank|upi|transaction|login|unlock|payment|transfer|checkout)\b|to\s+(?:confirm|verify|unlock|continue|pay|sign\s+in)\b)|^(?:the\s+)?pin(?:\s+(?:optional|required|\d+(?:\s*digits?)?))*$|\b(?:otp|2\s*fa|mfa|totp)\b|パスワード|パスコード|パスフレーズ|暗証番号|カード番号|カード名義|セキュリティコード|セキュリティ番号|有効期限|認証コード|確認コード|確認番号|ワンタイム|秘密鍵|シークレットキー|マイナンバー|密码|密碼|口令|通行码|通行碼|卡号|卡號|持卡人|安全码|安全碼|校验码|校驗碼|有效期|到期日|验证码|驗證碼|动态码|動態碼|动态口令|動態口令|一次性密码|一次性密碼|密钥|密鑰|私钥|私鑰|비밀번호|패스워드|암호|카드\s*번호|카드\s*소유자|보안\s*코드|보안\s*번호|유효\s*기간|만료일|인증\s*번호|인증\s*코드|확인\s*코드|일회용|비밀\s*키|보안\s*핀|пароль|код\s+доступа|номер\s+карты|владелец\s+карты|код\s+безопасности|срок\s+действия|код\s+подтверждения|проверочный\s+код|одноразовый\s+код|пин\s*код|секретный\s+ключ|كلمة\s+المرور|كلمة\s+السر|رقم\s+البطاقة|رمز\s+الأمان|رمز\s+التحقق|تاريخ\s+الانتهاء|الرقم\s+السري|\b(?:credit|debit|payment)\s+card\b|\b(?:card|cc|payment)\s+(?:details?|info(?:rmation)?)\b|\b(?:billing|bank)\s+card\b|^card(?:\s+(?:details?|info(?:rmation)?|payment))?$|^(?:(?:account|identity|login|log\s+in|sign\s+in|security|sms|email|e\s*mail|phone|user|device|code|payment)\s+)?verif(?:y|ication)(?:\s+(?:step|check|challenge|code))?$|^auth(?:enticat(?:e|ion)|oriz(?:e|ation))$|\b(?:kreditkarte|tarjeta\s+de\s+(?:credito|debito|pago)|carte\s+(?:bancaire|de\s+credit|de\s+debit)|carta\s+di\s+(?:credito|debito)|cartao\s+de\s+(?:credito|debito))\b|クレジットカード|デビットカード|プリペイドカード|银行卡|銀行卡|信用卡|借记卡|借記卡|신용카드|체크카드|банковск[\p{L}]*\s+карт[\p{L}]*|кредитн[\p{L}]*\s+карт[\p{L}]*|بطاقة\s+(?:الائتمان|الدفع)/iu;
/** Deterministic O(n) ordinary-field recognizer (no backtracking regex): returns true ONLY when a short normalized label consists solely of ordinary non-person address/contact/neutral field terms with at least one core field term. Person-name fields (`Full name`, `First name`, `Last name`) are NEVER exempted so cardholder inputs with payment descriptions, groups, or identifiers always redact (Round 20 P2-3, Round 29 P1-2, Round 34 P1-1). */
function isOrdinaryFieldName(normText) {
  const raw = String(normText ?? '').trim();
  if (!raw || raw.length > 160) return false;
  const tokens = raw.toLowerCase().split(/\s+/);
  if (tokens.length === 0 || tokens.length > 16) return false;
  const quals = new Set(['billing', 'shipping', 'mailing', 'home', 'work', 'delivery', 'residential', 'business', 'contact', 'recipient', 'optional', 'required', 'or', 'and']);
  const oneWord = new Set([
    'postal', 'postcode', 'zip', 'zipcode', 'city', 'town', 'state', 'province', 'region', 'country', 'county',
    'street', 'address', 'apt', 'apartment', 'suite', 'unit', 'email', 'phone', 'company',
    'postleitzahl', 'rechnungsadresse', 'lieferadresse', 'strasse', 'stadt', 'land', 'ciudad', 'pais',
    'ville', 'pays', 'indirizzo', 'citta', 'cep', 'endereco',
    '郵便番号', '住所', '請求先住所', '市区町村', 'メール', 'メールアドレス', '電話番号', '検索', 'クーポンコード',
    '邮政编码', '郵政編碼', '邮编', '郵編', '地址', '账单地址', '賬單地址', '城市', '搜索',
    '우편번호', '주소', '검색', 'адрес', 'город', 'поиск',
  ]);
  const twoWord = new Set([
    'postal code', 'post code', 'zip code', 'street address', 'address line', 'promo code', 'coupon code',
    'discount code', 'voucher code', 'referral code', 'e mail', 'email address', 'phone number',
    'company name', 'card title', 'map pin', 'pin note',
    'postcard number', 'codigo postal', 'code postal', 'codice postale', '청구 주소', 'почтовый индекс',
  ]);
  const threeWord = new Set([
    'e mail address', 'pin to top', 'direccion de facturacion', 'direccion de envio',
    'adresse de facturation', 'adresse de livraison',
  ]);
  const hintPrefixes1 = new Set(['max', 'maximum', 'min', 'minimum', 'exact', 'exactly', 'only']);
  const hintAdjs = new Set(['alphanumeric', 'numeric', 'alphabetic', 'alpha', 'uppercase', 'lowercase']);
  const hintUnits = new Set([
    'digit', 'digits', 'char', 'chars', 'character', 'characters', 'letter', 'letters', 'number', 'numbers',
    'ziffer', 'ziffern', 'zeichen', 'chiffre', 'chiffres', 'caractere', 'caracteres', 'digito', 'digitos', 'cifra', 'cifre',
  ]);
  const isSmallCount = (tok) => /^[1-9]\d?$/.test(tok);
  let hasCore = false;
  let hasHint = false;
  let i = 0;
  while (i < tokens.length) {
    if (i + 2 < tokens.length && threeWord.has(`${tokens[i]} ${tokens[i + 1]} ${tokens[i + 2]}`)) {
      hasCore = true;
      i += 3;
      continue;
    }
    if (i + 2 < tokens.length && tokens[i] === 'address' && tokens[i + 1] === 'line' && /^\d+$/.test(tokens[i + 2])) {
      hasCore = true;
      i += 3;
      continue;
    }
    if (i + 1 < tokens.length) {
      const pair = `${tokens[i]} ${tokens[i + 1]}`;
      if (twoWord.has(pair)) {
        hasCore = true;
        i += 2;
        continue;
      }
    }
    if (oneWord.has(tokens[i])) {
      hasCore = true;
      i += 1;
      continue;
    }
    if (quals.has(tokens[i])) {
      i += 1;
      continue;
    }
    if (!hasHint) {
      let j = i;
      if (j + 1 < tokens.length && ((tokens[j] === 'up' && tokens[j + 1] === 'to') || (tokens[j] === 'at' && (tokens[j + 1] === 'least' || tokens[j + 1] === 'most')))) {
        j += 2;
      } else if (hintPrefixes1.has(tokens[j])) {
        j += 1;
      }
      if (j < tokens.length && isSmallCount(tokens[j])) {
        j += 1;
        if (j + 1 < tokens.length && (tokens[j] === 'to' || tokens[j] === 'or') && isSmallCount(tokens[j + 1])) {
          j += 2;
        } else if (j < tokens.length && isSmallCount(tokens[j])) {
          j += 1;
        }
        if (j < tokens.length && hintAdjs.has(tokens[j])) j += 1;
        if (j < tokens.length && hintUnits.has(tokens[j])) {
          hasHint = true;
          i = j + 1;
          continue;
        }
      }
    }
    return false;
  }
  return hasCore;
}
/** Bounded fail-closed worker-side secret text matcher: rejects oversized inputs BEFORE normalization/regex execution (Round 28 P1-2). */
const WORKER_TEXT_MAX = 4_096;
function matchesSecretText(text, matcher = SECRET_NAME) {
  const raw = String(text ?? '');
  if (!raw) return false;
  if (raw.length > WORKER_TEXT_MAX) return true;
  return matcher.test(normalizeSecretText(raw));
}
/** Explicit secret-entry instructions that ALWAYS redact a field's contextual description even when its primary name is ordinary (omits passive payment-card mentions plus ambiguous expiry and generic N-digit code guidance that routinely appear on ordinary promo/postal/card-title fields, Round 22 P1-3, Round 37 P2-4). */
const STRONG_SECRET_DESC = new RegExp(
  SECRET_NAME.source
    .replace(/\|\\b\(\?:credit\|debit\|payment\)\\s\+card\\b[\s\S]*$/, '')
    .replace('|\\b(?:valid|good)\\s+(?:thru|through)\\b|\\bexp(?:ir(?:es|y|ation))?\\s*(?:date|month|year|mm|yy|yyyy)\\b|^exp(?:ir(?:es|y|ation))?(?:\\s+(?:optional|required|date|month|year|mm|yy|yyyy|on))*$|^mm\\s*yy(?:yy)?$', '')
    .replace('\\s*digit\\s*(?:code|pin|otp|token)\\b', '\\s*digit\\s*(?:pin|otp|token)\\b'),
  'iu',
);
/** Passive payment-card context phrases allowed inside an otherwise strictly ordinary address/postal primary label (never person names, never explicit secret terms or extra digits, Round 31 P2-4, Round 33 P2-4). */
const PASSIVE_CARD_PHRASE_RE = /\b(?:(?:as\s+)?(?:(?:shown|listed|printed|registered|used|linked|associated)\s+)?(?:on|for|of|from|with|to)\s+|matching\s+)(?:(?:the|your|this|a)\s+)?(?:(?:credit|debit|payment)\s+)?card\b|\b(?:(?:the|your|this|a)\s+)?(?:(?:credit|debit|payment)\s+card|kreditkarte|tarjeta\s+de\s+(?:credito|debito|pago)|carte\s+(?:bancaire|de\s+credit|de\s+debit)|carta\s+di\s+(?:credito|debito)|cartao\s+de\s+(?:credito|debito))\b|クレジットカード|デビットカード|プリペイドカード|银行卡|銀行卡|信用卡|借记卡|借記卡|신용카드|체크카드|банковск[\p{L}]*\s+карт[\p{L}]*|кредитн[\p{L}]*\s+карт[\p{L}]*|بطاقة\s+(?:الائتمان|الدفع)/giu;
function isPassiveCardDecoratedOrdinary(normText, strongDescRe = STRONG_SECRET_DESC, isOrdinaryNorm = isOrdinaryFieldName) {
  const raw = String(normText ?? '').trim();
  if (!raw || raw.length > 200) return false;
  const stripped = raw.replace(PASSIVE_CARD_PHRASE_RE, ' ').replace(/\s+/g, ' ').trim();
  if (!stripped || stripped === raw || strongDescRe.test(stripped)) return false;
  return isOrdinaryNorm(stripped, false);
}
function isPrimarySecretText(text) {
  const raw = String(text ?? '');
  if (!raw) return false;
  if (raw.length > WORKER_TEXT_MAX) return true;
  const nv = normalizeSecretText(raw);
  return SECRET_NAME.test(nv) && !isPassiveCardDecoratedOrdinary(nv, STRONG_SECRET_DESC, isOrdinaryFieldName);
}
/** Maximum DOM nodes walked across one guarded tree read before failing closed. */
const GUARD_NODES_MAX = 50_000;
/** Maximum flagged elements tracked per frame before failing closed. */
const GUARD_FLAGGED_MAX = 500;
/** Maximum unique AX backendNodeIds queried in-world when a frame has marked wrappers before failing closed. */
const GUARD_RAW_NODES_MAX = 4_000;
/** Maximum concurrent CDP calls per in-world membership batch (P2-6). */
const GUARD_RESOLVE_CONCURRENCY = 32;
/** Maximum wall-clock duration (ms) for one guarded tree read before failing closed (P2-7). */
const GUARD_DEADLINE_MS = 5_000;
/** Maximum wall-clock duration (ms) for guard cleanup in `finally` so a stalled renderer cannot block the queue (P2-7). */
const GUARD_CLEANUP_MS = 1_000;
/** Maximum live guard entries kept per world before pruning stale/oldest entries. */
const GUARD_ENTRIES_MAX = 16;
/** Maximum age (ms) of an unconsumed guard entry before automatic expiry cleanup (P2-7). */
const GUARD_TTL_MS = 30_000;
/** Race a promise against a real timeout, always clearing the timer so stalled CDP/scripting calls settle cleanly (P2-7, Round 6 P2-4). */
function withTimeout(promise, ms, fallback = null, onTimeout = null) {
  const wait = Math.max(1, ms);
  let timer;
  const timeout = new Promise((resolve) => {
    timer = setTimeout(() => {
      if (typeof onTimeout === 'function') onTimeout();
      resolve(fallback);
    }, wait);
  });
  return Promise.race([Promise.resolve(promise).catch(() => fallback), timeout]).finally(() => clearTimeout(timer));
}
/** Per-worker monotonic token, domain-enable epoch, and serialization queue so overlapping `hear` reads never clobber each other. */
let guardTokenSeq = 0;
let domCssEpoch = 0;
let hearTreeQueue = Promise.resolve();
/**
 * The states a secret field keeps: Chrome's own booleans and tokens, none the page's text. A field counted as one
 * unread (past the fields checked, or not described) still says whether it is checked, pressed, open or chosen.
 */
const SECRET_STATES = new Set(['focusable', 'focused', 'disabled', 'required', 'invalid', 'editable', 'readonly', 'hidden', 'multiline', 'checked', 'pressed', 'expanded', 'selected']);
/** Explicit allowlist of AX properties emitted on non-secret nodes (Round 8 P1-3). */
const OUT_AX_PROPS = new Set([...SECRET_STATES, 'level']);
/** Maximum same-URL sibling frames probed when binding one selected child CDP frame to its extension frameId (Round 8 P2-5). */
const CHILD_PROBE_MAX = 16;
/** Maximum direct same-origin child frame owners queried per parent via `DOM.getFrameOwner` (Round 9 P2-4). */
const FRAME_OWNERS_MAX = 64;
const AX_NODES_MAX = 50_000;
const AX_REF_EDGES_MAX = 200_000;
const isFrameNode = (n) => !n.secret && (n.role?.value === 'Iframe' || n.role?.value === 'IframePresentational') && Number.isInteger(n.backendDOMNodeId);

/** Recursively collect every integer `backendDOMNodeId` referenced by an AXValue (`relatedNodes` and `sources`, Round 8 P1-3, Round 36 P2-4 bounded edge budget). */
function collectAxValueRefs(axVal, out, depth = 0, budget = null) {
  if (!axVal || typeof axVal !== 'object' || depth > 2 || budget?.exceeded) return;
  if (Array.isArray(axVal.relatedNodes)) {
    for (const rn of axVal.relatedNodes) {
      if (budget && ++budget.edges > budget.maxEdges) { budget.exceeded = true; return; }
      if (Number.isInteger(rn?.backendDOMNodeId)) out.add(rn.backendDOMNodeId);
    }
  }
  if (Array.isArray(axVal.sources)) {
    for (const src of axVal.sources) {
      if (budget?.exceeded) return;
      if (!src || typeof src !== 'object') continue;
      if (Array.isArray(src.relatedNodes)) {
        for (const rn of src.relatedNodes) {
          if (budget && ++budget.edges > budget.maxEdges) { budget.exceeded = true; return; }
          if (Number.isInteger(rn?.backendDOMNodeId)) out.add(rn.backendDOMNodeId);
        }
      }
      collectAxValueRefs(src.value, out, depth + 1, budget);
      collectAxValueRefs(src.attributeValue, out, depth + 1, budget);
      collectAxValueRefs(src.nativeSourceValue, out, depth + 1, budget);
    }
  }
}

/** Collect every integer `backendDOMNodeId` referenced across properties, name, description, value, and ignoredReasons (Round 8 P1-3, Round 36 P2-4). */
function collectAxNodeRefs(node, budget = null) {
  const refs = new Set();
  if (!node || typeof node !== 'object' || budget?.exceeded) return refs;
  collectAxValueRefs(node.name, refs, 0, budget);
  collectAxValueRefs(node.description, refs, 0, budget);
  collectAxValueRefs(node.value, refs, 0, budget);
  for (const p of node.properties ?? []) {
    if (budget?.exceeded) return refs;
    collectAxValueRefs(p?.value, refs, 0, budget);
  }
  for (const r of node.ignoredReasons ?? []) {
    if (budget?.exceeded) return refs;
    collectAxValueRefs(r?.value, refs, 0, budget);
  }
  return refs;
}

/** Collect bounded individual text strings from browser-computed AX name/description sources, including superseded native labels (Round 14 P1-2, Round 21 P2-3). */
function collectAxSourceList(axVal) {
  if (!axVal || !Array.isArray(axVal.sources)) return [];
  const parts = [];
  let total = 0;
  for (const src of axVal.sources) {
    if (!src || typeof src !== 'object') continue;
    for (const cand of [src.value?.value, src.attributeValue?.value, src.nativeSourceValue?.value]) {
      if (typeof cand !== 'string' || !cand) continue;
      if (total + cand.length > 4_096) {
        const slice = cand.slice(0, Math.max(0, 4_096 - total));
        if (slice) parts.push(slice);
        return parts;
      }
      parts.push(cand);
      total += cand.length;
    }
  }
  return parts;
}

/** Project a CDP AXNode onto an explicit minimal schema, stripping `sources`, `description`, `ignoredReasons`, `chromeRole`, and `relatedNodes` (Round 8 P1-3). */
function projectAxNode(n, mode, drop) {
  const allow = mode === 'secret' ? SECRET_STATES : OUT_AX_PROPS;
  const cleanProps = n.properties
    ? n.properties
      .filter((p) => p && allow.has(p.name) && !p.value?.relatedNodes && (p.name === 'level' ? typeof p.value?.value === 'number' : typeof p.value?.value !== 'number'))
      .map((p) => ({ name: p.name, value: { ...(p.value.type !== undefined ? { type: p.value.type } : {}), value: p.value.value } }))
    : undefined;
  const out = { nodeId: n.nodeId };
  if (n.parentId !== undefined) out.parentId = n.parentId;
  if (n.ignored !== undefined) out.ignored = n.ignored;
  if (n.role && n.role.value !== undefined) out.role = { value: n.role.value };
  if (mode === 'plain') {
    if (n.name && n.name.value !== undefined) out.name = { value: n.name.value };
    if (n.value && n.value.value !== undefined) out.value = { value: n.value.value };
  }
  if (Number.isInteger(n.backendDOMNodeId)) out.backendDOMNodeId = n.backendDOMNodeId;
  if (cleanProps !== undefined) out.properties = cleanProps;
  if (mode === 'secret') {
    out.childIds = [];
    out.secret = true;
  } else if (n.childIds !== undefined) {
    out.childIds = drop && drop.size ? n.childIds.filter((c) => !drop.has(c)) : [...n.childIds];
  }
  return out;
}

/** Whether an element carries an Impeccable secret marker attribute (`data-impeccable-secret-field` or `…-maybe`). */
function secretMarker(node) {
  const attrs = node?.attributes ?? [];
  for (let i = 0; i < attrs.length; i += 2) {
    if (SECRET_MARKERS.has(String(attrs[i]).toLowerCase())) return true;
  }
  return false;
}

/** A field that may hold a password, payment card or one-time code, by its element's own attributes or label (`coverSecrets` + REN-3303). */
function secretField(node, label = '', textLike = true) {
  const attrs = node?.attributes ?? [];
  const rawAttr = (name) => { for (let i = 0; i + 1 < attrs.length; i += 2) if (String(attrs[i]).toLowerCase() === name) return String(attrs[i + 1]); return ''; };
  const attr = (name) => rawAttr(name).toLowerCase();
  const ac = attr('autocomplete');
  if (ac.length > 4_096) return true;
  const tokens = ac.split(/\s+/);
  const input = String(node?.nodeName ?? '').toUpperCase() === 'INPUT';
  if (input && attr('type') === 'password') return true;
  if (secretMarker(node)) return true;
  if (tokens.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return true;
  const namedField = input ? !NON_TEXT_INPUT.test(attr('type')) : textLike;
  if (namedField) {
    const labelStr = String(label ?? '');
    if (labelStr.length > WORKER_TEXT_MAX) return true;
    const normLabel = labelStr ? normalizeSecretText(labelStr) : '';
    const passiveOrdLabel = Boolean(normLabel && isPassiveCardDecoratedOrdinary(normLabel, STRONG_SECRET_DESC, isOrdinaryFieldName));
    if (normLabel && SECRET_NAME.test(normLabel) && !passiveOrdLabel) return true;
    let ordinaryPrimary = Boolean(normLabel && (isOrdinaryFieldName(normLabel, true) || passiveOrdLabel));
    let ordinaryAddress = Boolean(normLabel && (isOrdinaryFieldName(normLabel, false) || passiveOrdLabel));
    let broadCardIdent = false;
    for (const name of ['name', 'id', 'placeholder', 'aria-label']) {
      const val = rawAttr(name);
      if (val.length > WORKER_TEXT_MAX) return true;
      if (val) {
        const n = normalizeSecretText(val);
        const passiveOrd = isPassiveCardDecoratedOrdinary(n, STRONG_SECRET_DESC, isOrdinaryFieldName);
        if (name === 'name' || name === 'id') {
          if (STRONG_SECRET_DESC.test(n)) return true;
          if (SECRET_NAME.test(n)) broadCardIdent = true;
        } else if (SECRET_NAME.test(n) && !passiveOrd) {
          return true;
        }
        if (name !== 'id') {
          if (isOrdinaryFieldName(n, true) || passiveOrd) ordinaryPrimary = true;
          if (isOrdinaryFieldName(n, false) || passiveOrd) ordinaryAddress = true;
        }
      }
    }
    if (broadCardIdent && !ordinaryAddress) return true;
    const descRe = ordinaryPrimary ? STRONG_SECRET_DESC : SECRET_NAME;
    for (const name of ['title', 'aria-description']) {
      const val = rawAttr(name);
      if (val && matchesSecretText(val, descRe)) return true;
    }
  }
  return false;
}

/**
 * Runs inside the frame's isolated reading world before `Accessibility.getFullAXTree` (REN-3303, REN-3304).
 * Tracks secret fields and marked wrapper elements without reading marked secret text, hashes field signatures
 * instead of retaining raw label text (P2-5), arms an automatic expiry timer (P2-7), and keeps observers active
 * through membership checks and `withoutSecrets` DOM descriptions until `sealTreeGuardInWorld` (P1-1).
 */
function armTreeGuardInWorld(token, homeOrigin, namePattern, normFn, maxNodes, maxFlagged, maxEntries, ttlMs, strongDescPattern = '', ordinaryFn = null) {
  const KEY = '__impeccableTreeGuards';
  const OWNER_KEY = '__impeccableCleanSheetOwners';
  const observers = [];
  const listeners = [];
  const cleanupState = (st) => {
    if (st?.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(st.timer); } catch {} }
    for (const mo of st?.observers ?? []) { try { mo.disconnect(); } catch {} }
    for (const l of st?.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
  };
  const disconnectAll = () => cleanupState({ observers, listeners });
  try {
    const ownerReg = globalThis[OWNER_KEY];
    const verifiedCleanOwners = (ownerReg instanceof Map && ownerReg.get(token) instanceof Set) ? ownerReg.get(token) : new Set();
    if (ownerReg instanceof Map) ownerReg.delete(token);
    // Revalidate document origin inside the isolated world itself so stale frame-tree URLs can never authorize a cross-origin read (Round 7 P1-2).
    const href = String(globalThis.location?.href ?? '');
    const origin = String(globalThis.location?.origin ?? '');
    const sameOrigin = !href || href === 'about:blank' || href === 'about:srcdoc' || (homeOrigin !== null && origin === homeOrigin);
    if (!sameOrigin) return { armed: false, token, overflow: true };
    const guards = (globalThis[KEY] instanceof Map) ? globalThis[KEY] : (globalThis[KEY] = new Map());
    const now = Date.now();
    for (const [k, prev] of guards) {
      if (!prev || (now - (prev.armedAt ?? 0)) > ttlMs) {
        cleanupState(prev);
        guards.delete(k);
      }
    }
    while (guards.size >= maxEntries) {
      const oldest = guards.keys().next().value;
      if (oldest === undefined) break;
      cleanupState(guards.get(oldest));
      guards.delete(oldest);
    }
    const re = new RegExp(namePattern, 'iu');
    const isOrdinaryNorm = typeof ordinaryFn === 'function' ? ordinaryFn : (normText) => {
      const raw = String(normText ?? '').trim();
      if (!raw || raw.length > 160) return false;
      const tokens = raw.toLowerCase().split(/\s+/);
      if (tokens.length === 0 || tokens.length > 16) return false;
      const quals = new Set(['billing', 'shipping', 'mailing', 'home', 'work', 'delivery', 'residential', 'business', 'contact', 'recipient', 'optional', 'required', 'or', 'and']);
      const oneWord = new Set(['postal', 'postcode', 'zip', 'zipcode', 'city', 'town', 'state', 'province', 'region', 'country', 'county', 'street', 'address', 'apt', 'apartment', 'suite', 'unit', 'email', 'phone', 'company', 'postleitzahl', 'rechnungsadresse', 'lieferadresse', 'strasse', 'stadt', 'land', 'ciudad', 'pais', 'ville', 'pays', 'indirizzo', 'citta', 'cep', 'endereco', '郵便番号', '住所', '請求先住所', '市区町村', 'メール', 'メールアドレス', '電話番号', '検索', 'クーポンコード', '邮政编码', '郵政編碼', '邮编', '郵編', '地址', '账单地址', '賬單地址', '城市', '搜索', '우편번호', '주소', '검색', 'адрес', 'город', 'поиск']);
      const twoWord = new Set(['postal code', 'post code', 'zip code', 'street address', 'address line', 'promo code', 'coupon code', 'discount code', 'voucher code', 'referral code', 'e mail', 'email address', 'phone number', 'company name', 'card title', 'map pin', 'pin note', 'postcard number', 'codigo postal', 'code postal', 'codice postale', '청구 주소', 'почтовый индекс']);
      const threeWord = new Set(['e mail address', 'pin to top', 'direccion de facturacion', 'direccion de envio', 'adresse de facturation', 'adresse de livraison']);
      const hintPrefixes1 = new Set(['max', 'maximum', 'min', 'minimum', 'exact', 'exactly', 'only']);
      const hintAdjs = new Set(['alphanumeric', 'numeric', 'alphabetic', 'alpha', 'uppercase', 'lowercase']);
      const hintUnits = new Set(['digit', 'digits', 'char', 'chars', 'character', 'characters', 'letter', 'letters', 'number', 'numbers', 'ziffer', 'ziffern', 'zeichen', 'chiffre', 'chiffres', 'caractere', 'caracteres', 'digito', 'digitos', 'cifra', 'cifre']);
      const isSmallCount = (tok) => /^[1-9]\d?$/.test(tok);
      let hasCore = false;
      let hasHint = false;
      let i = 0;
      while (i < tokens.length) {
        if (i + 2 < tokens.length && threeWord.has(`${tokens[i]} ${tokens[i + 1]} ${tokens[i + 2]}`)) { hasCore = true; i += 3; continue; }
        if (i + 2 < tokens.length && tokens[i] === 'address' && tokens[i + 1] === 'line' && /^\d+$/.test(tokens[i + 2])) { hasCore = true; i += 3; continue; }
        if (i + 1 < tokens.length) {
          const pair = `${tokens[i]} ${tokens[i + 1]}`;
          if (twoWord.has(pair)) { hasCore = true; i += 2; continue; }
        }
        if (oneWord.has(tokens[i])) { hasCore = true; i += 1; continue; }
        if (quals.has(tokens[i])) { i += 1; continue; }
        if (!hasHint) {
          let j = i;
          if (j + 1 < tokens.length && ((tokens[j] === 'up' && tokens[j + 1] === 'to') || (tokens[j] === 'at' && (tokens[j + 1] === 'least' || tokens[j + 1] === 'most')))) j += 2;
          else if (hintPrefixes1.has(tokens[j])) j += 1;
          if (j < tokens.length && isSmallCount(tokens[j])) {
            j += 1;
            if (j + 1 < tokens.length && (tokens[j] === 'to' || tokens[j] === 'or') && isSmallCount(tokens[j + 1])) j += 2;
            else if (j < tokens.length && isSmallCount(tokens[j])) j += 1;
            if (j < tokens.length && hintAdjs.has(tokens[j])) j += 1;
            if (j < tokens.length && hintUnits.has(tokens[j])) { hasHint = true; i = j + 1; continue; }
          }
        }
        return false;
      }
      return hasCore;
    };
    const strongDescRe = typeof strongDescPattern === 'string' && strongDescPattern
      ? new RegExp(strongDescPattern, 'iu')
      : new RegExp(
        namePattern
          .replace(/\|\\b\(\?:credit\|debit\|payment\)\\s\+card\\b[\s\S]*$/, '')
          .replace('|\\b(?:valid|good)\\s+(?:thru|through)\\b|\\bexp(?:ir(?:es|y|ation))?\\s*(?:date|month|year|mm|yy|yyyy)\\b|^exp(?:ir(?:es|y|ation))?(?:\\s+(?:optional|required|date|month|year|mm|yy|yyyy|on))*$|^mm\\s*yy(?:yy)?$', '')
          .replace('\\s*digit\\s*(?:code|pin|otp|token)\\b', '\\s*digit\\s*(?:pin|otp|token)\\b'),
        'iu',
      );
    const norm = typeof normFn === 'function' ? normFn : (s) => String(s ?? '');
    const hash32 = (str) => {
      let h = 0x811c9dc5;
      for (let i = 0; i < str.length; i++) { h ^= str.charCodeAt(i); h = Math.imul(h, 0x01000193); }
      return (h >>> 0).toString(16);
    };
    const nonText = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|time)$/;
    const fieldRoles = new Set(['textbox', 'searchbox', 'combobox', 'checkbox', 'radio', 'switch', 'slider', 'spinbutton', 'listbox']);
    const textRoles = new Set(['textbox', 'searchbox', 'combobox', 'spinbutton', 'listbox']);
    const idWatchAttrs = ['id', 'for'];
    const mainWatchAttrs = ['type', 'autocomplete', 'name', 'slot', 'part', 'exportparts', 'placeholder', 'alt', 'title', 'aria-label', 'aria-description', 'aria-labelledby', 'aria-describedby', 'aria-owns', 'data-impeccable-secret-field', 'data-impeccable-secret-maybe', 'contenteditable', 'role'];
    const watchAttrs = [...idWatchAttrs, ...mainWatchAttrs];
    const LABEL_TEXT_MAX = 4_096;
    const ATTR_MAX = 4_096;
    // Bounded, fail-closed attribute reader: never silently truncates attributes used for classification or hashing (Round 9 P1-1).
    const readAttr = (el, k) => {
      const raw = el.getAttribute?.(k);
      if (raw == null) return { overflow: false, value: '' };
      const str = String(raw);
      if (str.length > ATTR_MAX) return { overflow: true, value: '' };
      return { overflow: false, value: str };
    };
    const matchesBoundedText = (str, matcher = re) => {
      if (!str) return false;
      if (str.length > ATTR_MAX) return true;
      return matcher.test(norm(str));
    };
    const passiveCardPhraseRe = /\b(?:(?:as\s+)?(?:(?:shown|listed|printed|registered|used|linked|associated)\s+)?(?:on|for|of|from|with|to)\s+|matching\s+)(?:(?:the|your|this|a)\s+)?(?:(?:credit|debit|payment)\s+)?card\b|\b(?:(?:the|your|this|a)\s+)?(?:(?:credit|debit|payment)\s+card|kreditkarte|tarjeta\s+de\s+(?:credito|debito|pago)|carte\s+(?:bancaire|de\s+credit|de\s+debit)|carta\s+di\s+(?:credito|debito)|cartao\s+de\s+(?:credito|debito))\b|クレジットカード|デビットカード|プリペイドカード|银行卡|銀行卡|信用卡|借记卡|借記卡|신용카드|체크카드|банковск[\p{L}]*\s+карт[\p{L}]*|кредитн[\p{L}]*\s+карт[\p{L}]*|بطاقة\s+(?:الائتمان|الدفع)/giu;
    const isPassiveCardOrdinaryNorm = (nv) => {
      const raw = String(nv ?? '').trim();
      if (!raw || raw.length > 200) return false;
      const stripped = raw.replace(passiveCardPhraseRe, ' ').replace(/\s+/g, ' ').trim();
      if (!stripped || stripped === raw || strongDescRe.test(stripped)) return false;
      return isOrdinaryNorm(stripped, false);
    };
    const isPrimaryNormSecret = (nv) => Boolean(nv && re.test(nv) && !isPassiveCardOrdinaryNorm(nv));
    const isPrimaryTextSecret = (str) => {
      if (!str) return false;
      if (str.length > ATTR_MAX) return true;
      return isPrimaryNormSecret(norm(str));
    };
    const isOrdinaryText = (str, allowPersonName = true) => {
      if (!str || str.length > 200) return false;
      const nv = norm(str);
      return Boolean(isOrdinaryNorm(nv, allowPersonName) || isPassiveCardOrdinaryNorm(nv));
    };
    const getShort = (el, k) => String(el.getAttribute?.(k) ?? '').slice(0, 64).toLowerCase();
    const isMarked = (el) => el?.nodeType === 1 && (el.hasAttribute('data-impeccable-secret-field') || el.hasAttribute('data-impeccable-secret-maybe'));
    const hasMarkedAncestor = (node) => {
      let cur = node;
      let hops = 0;
      while (cur && ++hops <= 200) {
        if (isMarked(cur)) return true;
        if (cur.assignedSlot) { cur = cur.assignedSlot; continue; }
        if (cur.parentNode) { cur = cur.parentNode; continue; }
        if (cur.host) { cur = cur.host; continue; }
        break;
      }
      return hops > 200;
    };
    const roleTokens = (el) => {
      const a = readAttr(el, 'role');
      if (a.overflow) return null;
      return a.value ? a.value.toLowerCase().split(/\s+/).filter(Boolean) : [];
    };
    const isEditable = (el) => el?.nodeType === 1 && el.hasAttribute('contenteditable') && getShort(el, 'contenteditable') !== 'false';
    const isField = (el) => {
      if (el?.nodeType !== 1) return false;
      const tag = el.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
      if (isEditable(el)) return true;
      const roles = roleTokens(el);
      return roles === null || roles.some((r) => fieldRoles.has(r));
    };
    const isTextLike = (el) => {
      const tag = el.tagName;
      if (tag === 'INPUT') return !nonText.test(getShort(el, 'type'));
      if (tag === 'TEXTAREA' || tag === 'SELECT' || isEditable(el)) return true;
      const roles = roleTokens(el);
      return roles === null || roles.some((r) => textRoles.has(r));
    };
    const isCustomEl = (node) => Boolean(node?.nodeType === 1 && (node.tagName?.includes('-') || node.hasAttribute?.('is')));
    // Custom elements matching `:defined` can hold unobservable `ElementInternals` accessible semantics unless explicit, non-empty DOM `role` + resolved `aria-label`/`aria-labelledby` + resolved `aria-description`/`aria-describedby` override them (verified in Chromium AccName precedence, Round 21 P1-1, Round 24 P1-2, P2-4, Round 25 P1-2).
    const isDefinedCustomEl = (node) => {
      if (!isCustomEl(node)) return false;
      if (typeof node.matches !== 'function') return true;
      try { return Boolean(node.matches(':defined')); } catch { return true; }
    };
    // Bounded, control-excluding observable-text check for custom ARIA overrides: never materializes oversized text nodes or reads nested value-bearing controls (Round 25 P1-2, Round 27 P2-2).
    const hasObservableNodeText = (node, subjectNode = null) => {
      if (!node || node.nodeType !== 1) return false;
      if (isMarked(node) || hasMarkedAncestor(node)) return false;
      const rootLbl = readAttr(node, 'aria-label');
      if (rootLbl.overflow) return false;
      if (isDefinedCustomEl(node) && !rootLbl.value.trim()) return false;
      if (rootLbl.value.trim()) return true;
      if (node.tagName === 'IMG') {
        const rootAlt = readAttr(node, 'alt');
        if (rootAlt.overflow) return false;
        if (rootAlt.value.trim()) return true;
      }
      const stack = [node];
      const visited = new Set();
      let enqueued = 1;
      let totalChars = 0;
      const pushObs = (child) => {
        if (++enqueued > 128) return false;
        stack.push(child);
        return true;
      };
      while (stack.length) {
        const cur = stack.pop();
        if (!cur || visited.has(cur)) continue;
        visited.add(cur);
        if (cur.nodeType === 3) {
          const len = typeof cur.length === 'number' ? cur.length : String(cur.nodeValue ?? '').length;
          if (len > LABEL_TEXT_MAX || totalChars + len > LABEL_TEXT_MAX) return false;
          if (len > 0) {
            totalChars += len;
            const piece = typeof cur.substringData === 'function' ? cur.substringData(0, len) : String(cur.nodeValue ?? '');
            if (piece.trim()) return true;
          }
        } else if (cur.nodeType === 1) {
          if (isMarked(cur)) return false;
          if (cur === subjectNode) continue;
          if (isHiddenInput(cur)) continue;
          if (isValueBearingControl(cur)) return false;
          const curLbl = readAttr(cur, 'aria-label');
          if (curLbl.overflow) return false;
          if (cur !== node && isDefinedCustomEl(cur) && !curLbl.value.trim()) return false;
          if (curLbl.value.trim()) return true;
          if (cur.tagName === 'IMG') {
            const curAlt = readAttr(cur, 'alt');
            if (curAlt.overflow) return false;
            if (curAlt.value.trim()) return true;
          }
          if (cur.tagName === 'SLOT' && cur.getRootNode?.()?.slotAssignment === 'manual') return false;
          const sr = cur.shadowRoot;
          if (sr?.slotAssignment === 'manual') return false;
          if (sr?.childNodes) {
            if (sr.childNodes.length > 128 - enqueued) return false;
            for (let i = sr.childNodes.length - 1; i >= 0; i--) if (!pushObs(sr.childNodes[i])) return false;
          }
          if (cur.childNodes) {
            if (cur.childNodes.length > 128 - enqueued) return false;
            for (let i = cur.childNodes.length - 1; i >= 0; i--) if (!pushObs(cur.childNodes[i])) return false;
          }
        }
      }
      return false;
    };
    const hasNonEmptyDomOverride = (node, directAttr, refAttr, refProp) => {
      const direct = readAttr(node, directAttr);
      if (direct.overflow) return false;
      if (direct.value.trim()) return true;
      const rn = node.getRootNode?.() ?? document;
      const rawAttr = readAttr(node, refAttr);
      if (!rawAttr.overflow && rawAttr.value.trim() && typeof rn.getElementById === 'function') {
        const ids = rawAttr.value.trim().split(/\s+/).filter(Boolean);
        if (ids.length <= 64) {
          for (const id of ids) {
            const refEl = rn.getElementById(id);
            if (refEl && hasObservableNodeText(refEl, node)) return true;
          }
        }
      }
      const list = node?.[refProp];
      if (list && typeof list.length === 'number' && list.length <= 64) {
        for (let i = 0; i < list.length; i++) {
          if (list[i] && hasObservableNodeText(list[i], node)) return true;
        }
      }
      return false;
    };
    const hasObservableCustomGroupName = (node) => !isDefinedCustomEl(node) || hasNonEmptyDomOverride(node, 'aria-label', 'aria-labelledby', 'ariaLabelledByElements');
    const hasObservableCustomSemantics = (node) => !isDefinedCustomEl(node) || Boolean(
      String(node.getAttribute?.('role') ?? '').trim()
      && hasObservableCustomGroupName(node)
      && hasNonEmptyDomOverride(node, 'aria-description', 'aria-describedby', 'ariaDescribedByElements'),
    );
    const state = {
      token, armedAt: now, timer: null, secret: new Set(), markedWrappers: new Set(), markedAncestors: new Set(),
      mutated: new Set(), sigs: new Map(), fields: new Set(), customCandidates: new Set(), observedControls: new Set(),
      hadOpenShadow: new Set(), labelDeps: new Map(), groupDeps: new Map(), forLabels: new Map(), labelAncestors: new Set(), depAncestors: new Map(), idDeps: new Map(),
      observedRoots: new Set(), opaqueRoots: new Set(), partDynamicRoots: new Set(), slottedDynamicRoots: new Set(), animatedAnims: new Set(), dynamicContentSelectors: new Map(), conditionalStaticRules: new Map(), benignKeyframes: new Set(), unsafeKeyframes: new Set(), ownsIds: new Set(), ownsTargets: new Map(), cssMayCrossElements: false, cssOpaque: false,
      observers, listeners, overflow: false, invalidated: false, unsafeToRetry: false, checking: false, rootTitleSecret: false,
      hasNonFieldFlag: false, budget: 0, maxNodes, maxFlagged, flagged: null, enclosingSources: null,
      isMarked, hasMarkedAncestor, recordMarkedAncestors: null, isField, isTextLike, isDefinedCustomEl, hasObservableCustomGroupName, hasObservableCustomSemantics, matchesBoundedText, isPrimaryTextSecret, isOrdinaryText, strongDescRe, isSecretEl: null, sigOf: null, onMutation: null,
      observeRoot: null, labelTargetsOf: null, registerLabelDep: null, addFlag: null, checkAnimations: null,
    };
    state.phaseDeadlineAt = now + 1_500;
    state.cssMatchCount = 0;
    state.genContentCache = new Map();
    const step = () => {
      if (++state.budget > maxNodes || ((state.budget & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; return false; }
      return true;
    };
    const recordMarkedAncestors = (el, into = state.markedAncestors, ownerMap = null) => {
      const work = [el];
      const visited = new Set();
      while (work.length) {
        let cur = work.pop();
        let hops = 0;
        while (cur && ++hops <= 200) {
          if (visited.has(cur)) break;
          visited.add(cur);
          if (cur.nodeType === 1) into.add(cur);
          if (ownerMap && cur.nodeType === 1) {
            const owners = ownerMap.get(cur);
            if (owners) for (const ow of owners) if (!visited.has(ow)) work.push(ow);
          }
          if (cur.assignedSlot) { cur = cur.assignedSlot; continue; }
          if (cur.parentNode) { cur = cur.parentNode; continue; }
          if (cur.host) { cur = cur.host; continue; }
          break;
        }
        if (hops > 200) state.invalidated = true;
      }
    };
    state.recordMarkedAncestors = recordMarkedAncestors;
    const addFlag = (into, node) => {
      if (state.overflow || state.invalidated || !node) return false;
      into.add(node);
      if (node.nodeType === 1 && !isField(node)) state.hasNonFieldFlag = true;
      if (into.size > maxFlagged) { state.overflow = true; return false; }
      return true;
    };
    const registerDepAncestors = (node, field) => {
      if (!node || !field) return;
      let anc = node;
      let hops = 0;
      while (anc && ++hops <= 200) {
        if (anc.nodeType === 1) {
          state.labelAncestors.add(anc);
          let set = state.depAncestors.get(anc);
          if (!set) { set = new Set(); state.depAncestors.set(anc, set); }
          set.add(field);
        }
        anc = anc.assignedSlot ?? anc.parentNode ?? anc.host ?? null;
      }
      if (hops > 200) state.invalidated = true;
    };
    const registerLabelDep = (target, field) => {
      if (!target || !field) return;
      let deps = state.labelDeps.get(target);
      if (!deps) { deps = new Set(); state.labelDeps.set(target, deps); }
      deps.add(field);
      registerDepAncestors(target, field);
    };
    const collectAriaRefs = (node, fieldForIdDeps = null, attrs = ['aria-labelledby', 'aria-describedby'], props = ['ariaLabelledByElements', 'ariaDescribedByElements']) => {
      const refs = [];
      let truncated = false;
      const root = node.getRootNode?.() ?? document;
      for (const attr of attrs) {
        const full = String(node.getAttribute?.(attr) ?? '');
        if (full.length > 4_096) { truncated = true; continue; }
        const ids = full.split(/\s+/).filter(Boolean);
        if (ids.length > 64) { truncated = true; continue; }
        for (const id of ids) {
          if (fieldForIdDeps) {
            let dep = state.idDeps.get(id);
            if (!dep) { dep = new Set(); state.idDeps.set(id, dep); }
            dep.add(fieldForIdDeps);
          }
          // Resolve IDs strictly within the element's own tree scope (never cross shadow boundaries to document, Round 12 P2-3).
          const t = typeof root.getElementById === 'function' ? root.getElementById(id) : null;
          if (t) refs.push(t);
        }
      }
      for (const prop of props) {
        const list = node?.[prop];
        if (list && typeof list.length === 'number') {
          if (list.length > 64) { truncated = true; continue; }
          for (let i = 0; i < list.length; i++) if (list[i]) refs.push(list[i]);
        }
      }
      return { refs, truncated };
    };
    const registerGroupDep = (groupEl, field) => {
      if (!groupEl || !field) return;
      let deps = state.groupDeps.get(groupEl);
      if (!deps) { deps = new Set(); state.groupDeps.set(groupEl, deps); }
      deps.add(field);
      registerDepAncestors(groupEl, field);
    };
    const LABEL_TARGETS_MAX = 64;
    const FS_LEGEND_SCAN_MAX = 512;
    const labelTargetsOf = (el) => {
      const prim = collectAriaRefs(el, el, ['aria-labelledby'], ['ariaLabelledByElements']);
      const desc = collectAriaRefs(el, el, ['aria-describedby'], ['ariaDescribedByElements']);
      const primaryTargets = [];
      const primarySet = new Set();
      let targetsTruncated = false;
      const addBounded = (set, list, item) => {
        if (!item || set.has(item)) return true;
        if (list.length >= LABEL_TARGETS_MAX) { targetsTruncated = true; return false; }
        set.add(item);
        list.push(item);
        return true;
      };
      for (const r of prim.refs) if (!addBounded(primarySet, primaryTargets, r)) break;
      if (!targetsTruncated && el.labels) {
        if (el.labels.length > LABEL_TARGETS_MAX) {
          targetsTruncated = true;
        } else {
          for (let i = 0; i < el.labels.length; i++) {
            if ((i & 31) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; targetsTruncated = true; break; }
            if (!addBounded(primarySet, primaryTargets, el.labels[i])) break;
          }
        }
      }
      // Resolve tree-scoped external `<label for="id">` associations for custom controls (`contenteditable` / `role="textbox"`) that lack native `.labels` (Round 25 P1-3).
      const elId = readAttr(el, 'id');
      let forTruncated = elId.overflow;
      if (!forTruncated && elId.value) {
        let idDepSet = state.idDeps.get(elId.value);
        if (!idDepSet) { idDepSet = new Set(); state.idDeps.set(elId.value, idDepSet); }
        idDepSet.add(el);
        const forMap = state.forLabels.get(el.getRootNode?.() ?? document);
        const matchingLabels = forMap?.get(elId.value);
        if (matchingLabels) {
          if (matchingLabels.size > LABEL_TARGETS_MAX) {
            forTruncated = true;
          } else {
            let fi = 0;
            for (const lbl of matchingLabels) {
              if ((++fi & 31) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; forTruncated = true; break; }
              if (!addBounded(primarySet, primaryTargets, lbl)) { forTruncated = true; break; }
            }
          }
        }
      }
      // Custom text controls (contenteditable / ARIA textbox) lack native `.labels`: discover bounded enclosing `<label>` ancestors just as closed-root guards do (Round 22 P1-2).
      // Also collect bounded enclosing `<fieldset>` (`<legend>` / `aria-label` / `aria-labelledby`) and `[role="group"|"radiogroup"]` (`aria-label` / `aria-labelledby`) across composed ancestry (slot + shadow-host boundaries) for split OTP/PIN/card inputs without scanning arbitrary surrounding prose (Round 23 P1-3, Round 43 P1-1).
      const groupTargets = [];
      const groupSet = new Set();
      const groupLabelEls = [];
      let groupTruncated = false;
      let ancLbl = el.assignedSlot ?? el.parentNode ?? el.host ?? null;
      let lblHops = 0;
      while (ancLbl && ++lblHops <= 100) {
        if ((lblHops & 15) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; groupTruncated = true; break; }
        if (ancLbl.nodeType === 11) {
          if (ancLbl.slotAssignment === 'manual') { groupTruncated = true; break; }
          observeRoot(ancLbl);
          if (ancLbl.host) {
            state.hadOpenShadow.add(ancLbl.host);
            registerDepAncestors(ancLbl.host, el);
          }
        } else if (ancLbl.nodeType === 1) {
          if (ancLbl.tagName === 'LABEL' && !addBounded(primarySet, primaryTargets, ancLbl)) groupTruncated = true;
          const isFs = ancLbl.tagName === 'FIELDSET';
          const rToks = isFs ? [] : roleTokens(ancLbl);
          if (rToks === null) groupTruncated = true;
          const isGrp = isFs || (Array.isArray(rToks) && (rToks.includes('group') || rToks.includes('radiogroup')));
          if (isGrp) {
            if (!hasObservableCustomGroupName(ancLbl)) groupTruncated = true;
            groupLabelEls.push(ancLbl);
            const grpRefs = collectAriaRefs(ancLbl, el, ['aria-labelledby'], ['ariaLabelledByElements']);
            if (grpRefs.truncated) groupTruncated = true;
            for (const r of grpRefs.refs) if (!addBounded(groupSet, groupTargets, r)) { groupTruncated = true; break; }
            if (isFs) {
              let fsKids = 0;
              for (let c = ancLbl.firstElementChild; c; c = c.nextElementSibling) {
                if (++fsKids > FS_LEGEND_SCAN_MAX || ((fsKids & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { groupTruncated = true; break; }
                if (c.tagName === 'LEGEND' && !addBounded(groupSet, groupTargets, c)) { groupTruncated = true; break; }
              }
            }
          }
        }
        ancLbl = ancLbl.assignedSlot ?? ancLbl.parentNode ?? ancLbl.host ?? null;
      }
      const descTargets = [];
      const descSet = new Set();
      for (const r of desc.refs) if (!addBounded(descSet, descTargets, r)) break;
      return { primaryTargets, descTargets, groupTargets, groupLabelEls, targets: [...primaryTargets, ...descTargets, ...groupTargets], truncated: prim.truncated || desc.truncated || targetsTruncated || groupTruncated || forTruncated || lblHops > 100 || state.overflow };
    };
    const observedRoots = state.observedRoots;
    let observeRoot = () => {};
    const isHiddenInput = (node) => node?.nodeType === 1 && node.tagName === 'INPUT' && getShort(node, 'type') === 'hidden';
    const isValueBearingControl = (node) => node?.nodeType === 1 && !isHiddenInput(node) && (node.tagName === 'INPUT' || node.tagName === 'TEXTAREA' || node.tagName === 'SELECT' || node.tagName === 'PROGRESS' || node.tagName === 'METER' || isEditable(node) || isField(node));
    const blockBoundaryTags = new Set(['DIV', 'P', 'LI', 'DT', 'DD', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'SECTION', 'HEADER', 'FOOTER', 'ARTICLE', 'ASIDE', 'MAIN', 'NAV', 'TR', 'TD', 'TH', 'BLOCKQUOTE', 'PRE', 'FIGCAPTION', 'LEGEND', 'BR', 'HR', 'LABEL']);
    const isBlockBoundary = (el) => {
      if (el?.nodeType !== 1) return false;
      if (blockBoundaryTags.has(el.tagName)) return true;
      try {
        const d = typeof globalThis.getComputedStyle === 'function' ? globalThis.getComputedStyle(el)?.display : el.style?.display;
        if (typeof d === 'string' && d && !d.startsWith('inline') && d !== 'contents') return true;
      } catch {}
      return false;
    };
    const CSS_AFFECTING_PROPS = new Set(['content', 'display', 'visibility', 'content-visibility', 'all', 'counter-reset', 'counter-increment', 'counter-set', 'quotes', 'animation', 'animation-name', 'transition', 'transition-property']);
    const CSS_COUNTER_PROPS = new Set(['counter-reset', 'counter-increment', 'counter-set', 'quotes']);
    const CSS_CROSS_SEL_RE = /[+~]|:has\b|:nth-/i;
    const CSS_PART_SEL_RE = /::part\s*\(/i;
    const CSS_SLOTTED_SEL_RE = /::slotted\s*\(/i;
    const CSS_HOST_SEL_RE = /:host(?:-context)?\b/i;
    const CSS_STATE_PSEUDO_RE = /:(?:focus-within|focus-visible|focus|hover|active|checked|indeterminate|user-valid|user-invalid|valid|invalid|in-range|out-of-range|placeholder-shown|-webkit-autofill|autofill|target|visited|empty|blank|popover-open|open|modal|fullscreen|playing|paused|seeking|buffering|stalled|muted|volume-locked|picture-in-picture|current|past|future)(?![a-zA-Z0-9_-])|:state\s*\(/i;
    const CSS_STATE_PSEUDO_STRIP_RE = /:(?:focus-within|focus-visible|focus|hover|active|checked|indeterminate|user-valid|user-invalid|valid|invalid|in-range|out-of-range|placeholder-shown|-webkit-autofill|autofill|target|visited|empty|blank|popover-open|open|modal|fullscreen|playing|paused|seeking|buffering|stalled|muted|volume-locked|picture-in-picture|current|past|future)(?![a-zA-Z0-9_-])|:state\s*\([^)]*\)/gi;
    const CSS_RULE_MAX = 5_000;
    const CSS_WORK_MAX = 20_000;
    const CSS_DYN_SEL_MAX = 64;
    const CSS_DYN_SEL_CHARS_MAX = 4_096;
    const CSS_MATCH_MAX = 10_000;
    const cssDeadlineAt = Date.now() + 250;
    let cssRuleCount = 0;
    let cssWorkCount = 0;
    let cssDynSelCount = 0;
    let cssDynSelChars = 0;
    const cssSheetCache = new Map();
    const isLayerBlockRule = (r) => Boolean(
      (typeof globalThis.CSSLayerBlockRule === 'function' && r instanceof globalThis.CSSLayerBlockRule)
      || r?.constructor?.name === 'CSSLayerBlockRule',
    );
    const CSS_DYNAMIC_CONTENT_RE = /\b(?:var|attr|counter|counters|open-quote|close-quote|no-open-quote|no-close-quote)\s*\(?/i;
    const CSS_PURE_STATIC_CONTENT_RE = /^(?:\s*(?:\x22(?:[^\x22\\]|\\.)*\x22|\x27(?:[^\x27\\]|\\.)*\x27))+\s*$/;
    const isDynamicCssContent = (raw) => {
      if (typeof raw !== 'string' || !raw) return false;
      const trimmed = raw.trim().toLowerCase();
      if (!trimmed || trimmed === 'none' || trimmed === 'normal') return false;
      if (raw.length > 128) return true;
      return CSS_DYNAMIC_CONTENT_RE.test(trimmed);
    };
    const extractStaticCssText = (raw) => String(raw ?? '').replace(/\\([\x22\x27\\])/g, '$1').replace(/[\x22\x27]/g, ' ').replace(/\s+/g, ' ').trim();
    const analyzeRootCss = (root) => {
      if (!root || state.dynamicContentSelectors.has(root)) return;
      const rootDynamicSels = [];
      const rootCondStatic = [];
      state.dynamicContentSelectors.set(root, rootDynamicSels);
      state.conditionalStaticRules.set(root, rootCondStatic);
      const sheets = [];
      try { if (root.styleSheets) for (let i = 0; i < root.styleSheets.length; i++) if (root.styleSheets[i]) sheets.push(root.styleSheets[i]); } catch { state.cssMayCrossElements = true; state.cssOpaque = true; state.opaqueRoots.add(root); }
      try { if (root.adoptedStyleSheets) for (let i = 0; i < root.adoptedStyleSheets.length; i++) if (root.adoptedStyleSheets[i]) sheets.push(root.adoptedStyleSheets[i]); } catch { state.cssMayCrossElements = true; state.cssOpaque = true; state.opaqueRoots.add(root); }
      const visitedSheets = new Set();
      const analyzeSheet = (sheet, importDepth = 0) => {
        const cached = cssSheetCache.get(sheet);
        if (cached) return cached;
        const summary = { opaque: false, cross: false, partDynamic: false, slottedDynamic: false, unsafeKeyframes: [], benignKeyframes: [], dynamicSels: [], condStaticRules: [] };
        if (importDepth > 4 || visitedSheets.has(sheet)) {
          summary.opaque = true;
          summary.cross = true;
          return summary;
        }
        visitedSheets.add(sheet);
        let rules;
        try { rules = sheet.cssRules; } catch {
          const owner = importDepth === 0 ? sheet?.ownerNode : null;
          if (
            owner
            && owner.nodeType === 1
            && owner.tagName === 'LINK'
            && owner.ownerDocument === document
            && owner.getRootNode?.() === root
            && verifiedCleanOwners.has(owner)
            && owner.sheet === sheet
          ) {
            summary.cross = true;
            cssSheetCache.set(sheet, summary);
            return summary;
          }
          summary.opaque = true;
          summary.cross = true;
          cssSheetCache.set(sheet, summary);
          return summary;
        }
        const walkRules = (ruleList, parentSel = '', inConditional = false, depth = 0) => {
          if (!ruleList || summary.opaque) return;
          if (depth > 16) { summary.opaque = true; summary.cross = true; return; }
          for (let i = 0; i < ruleList.length; i++) {
            if (++cssRuleCount > CSS_RULE_MAX || ++cssWorkCount > CSS_WORK_MAX || ((cssWorkCount & 63) === 0 && Date.now() > cssDeadlineAt)) {
              summary.opaque = true;
              summary.cross = true;
              return;
            }
            const rule = ruleList[i];
            if (!rule) continue;
            // Inspect readable `@import` stylesheets recursively up to bounded depth; mark opaque only when unreadable and unverified (Round 39 P2-2).
            if (rule.type === 3) {
              const impSheet = rule.styleSheet;
              if (impSheet && importDepth < 4 && !visitedSheets.has(impSheet)) {
                const sub = analyzeSheet(impSheet, importDepth + 1);
                if (sub.opaque) summary.opaque = true;
                if (sub.cross) summary.cross = true;
                if (sub.partDynamic) summary.partDynamic = true;
                if (sub.slottedDynamic) summary.slottedDynamic = true;
                for (const nm of sub.unsafeKeyframes) summary.unsafeKeyframes.push(nm);
                for (const nm of sub.benignKeyframes) summary.benignKeyframes.push(nm);
                for (const sel of sub.dynamicSels) summary.dynamicSels.push(sel);
                for (const cr of sub.condStaticRules) summary.condStaticRules.push(cr);
              } else {
                summary.opaque = true;
                summary.cross = true;
              }
              continue;
            }
            // Classify `@keyframes` rules so provably benign transform/opacity animations (e.g. spinners) do not break reads while any `content`/`--*`/visibility/empty keyframe rule stays unsafe.
            if (rule.type === 7 && typeof rule.name === 'string' && rule.name) {
              const kfs = rule.cssRules;
              let unsafe = !kfs || kfs.length === 0;
              if (!unsafe) {
                for (let k = 0; k < kfs.length; k++) {
                  if (++cssWorkCount > CSS_WORK_MAX || ((cssWorkCount & 63) === 0 && Date.now() > cssDeadlineAt)) {
                    summary.opaque = true;
                    summary.cross = true;
                    return;
                  }
                  const kf = kfs[k];
                  if (!kf?.style || kf.style.length === 0) { unsafe = true; break; }
                  for (let j = 0; j < kf.style.length; j++) {
                    if (++cssWorkCount > CSS_WORK_MAX) { summary.opaque = true; summary.cross = true; return; }
                    const prop = String(kf.style[j] ?? '').toLowerCase();
                    if (prop.startsWith('--') || CSS_AFFECTING_PROPS.has(prop)) { unsafe = true; break; }
                  }
                  if (unsafe) break;
                }
              }
              if (unsafe) summary.unsafeKeyframes.push(rule.name);
              else summary.benignKeyframes.push(rule.name);
              continue;
            }
            const sel = typeof rule.selectorText === 'string' ? rule.selectorText : '';
            const fullSel = parentSel && sel ? (sel.includes('&') ? sel.replace(/&/g, parentSel) : `${parentSel} ${sel}`) : (sel || parentSel);
            if (rule.style && typeof rule.style.length === 'number') {
              let touchesAffecting = false;
              let touchesCounter = false;
              let touchesDynamicContent = false;
              let condStaticText = '';
              for (let j = 0; j < rule.style.length; j++) {
                if (++cssWorkCount > CSS_WORK_MAX || ((cssWorkCount & 63) === 0 && Date.now() > cssDeadlineAt)) {
                  summary.opaque = true;
                  summary.cross = true;
                  return;
                }
                const prop = String(rule.style[j] ?? '').toLowerCase();
                if (prop.startsWith('--') || CSS_AFFECTING_PROPS.has(prop)) touchesAffecting = true;
                if (CSS_COUNTER_PROPS.has(prop)) touchesCounter = true;
                if (prop === 'all') {
                  touchesDynamicContent = true;
                } else if (prop === 'content') {
                  const val = String(rule.style.getPropertyValue?.(prop) ?? '');
                  const trimmedVal = val.trim().toLowerCase();
                  const hasNonEmptyContent = Boolean(trimmedVal && trimmedVal !== 'none' && trimmedVal !== 'normal' && trimmedVal !== '""' && trimmedVal !== "''");
                  // State-dependent (`:hover`, `:focus`, etc.) and conditional (`@media`, `@container`, `@supports`) generated content can flip without DOM or stylesheet mutations: classify bounded static literals through normal label rules while unconditionally redacting non-literal/dynamic expressions (Round 35 P1-1, Round 36 P2-3).
                  if (isDynamicCssContent(val)) {
                    touchesDynamicContent = true;
                  } else if (hasNonEmptyContent && (inConditional || CSS_STATE_PSEUDO_RE.test(fullSel) || CSS_CROSS_SEL_RE.test(fullSel))) {
                    if (val.length <= 128 && CSS_PURE_STATIC_CONTENT_RE.test(val)) {
                      const staticText = extractStaticCssText(val);
                      if (staticText && isPrimaryTextSecret(staticText)) touchesDynamicContent = true;
                      else if (staticText) condStaticText = condStaticText ? `${condStaticText} ${staticText}` : staticText;
                    } else {
                      touchesDynamicContent = true;
                    }
                  }
                }
              }
              if (touchesAffecting && (touchesCounter || !fullSel || CSS_CROSS_SEL_RE.test(fullSel) || CSS_PART_SEL_RE.test(fullSel) || CSS_SLOTTED_SEL_RE.test(fullSel) || CSS_HOST_SEL_RE.test(fullSel))) summary.cross = true;
              if ((touchesDynamicContent || condStaticText) && fullSel) {
                for (const part of fullSel.split(',')) {
                  // Cross-boundary `::part(...)` and `::slotted(...)` selectors style elements in another tree scope where `Element.matches()` cannot evaluate them: record per-root cross-boundary taint so affected parts/slotted nodes fail closed (Round 42 P1-1).
                  if (CSS_PART_SEL_RE.test(part)) {
                    summary.partDynamic = true;
                    summary.cross = true;
                    continue;
                  }
                  if (CSS_SLOTTED_SEL_RE.test(part)) {
                    summary.slottedDynamic = true;
                    summary.cross = true;
                    continue;
                  }
                  const pos = /::?before\b/i.test(part) ? 'before' : 'after';
                  let base = part.replace(/::?(?:before|after|marker)\b/gi, '').trim();
                  if (CSS_STATE_PSEUDO_RE.test(base)) {
                    base = /:(?:not|is|where|has)\s*\(/i.test(base) ? '*' : base.replace(CSS_STATE_PSEUDO_STRIP_RE, '').replace(/\s+/g, ' ').trim();
                  }
                  if (CSS_HOST_SEL_RE.test(base)) base = '*';
                  base = base || '*';
                  cssDynSelCount += 1;
                  cssDynSelChars += base.length + (touchesDynamicContent ? 0 : condStaticText.length);
                  if (cssDynSelCount > CSS_DYN_SEL_MAX || cssDynSelChars > CSS_DYN_SEL_CHARS_MAX) {
                    summary.opaque = true;
                    summary.cross = true;
                    state.dynamicSelsTruncated = true;
                    return;
                  }
                  if (touchesDynamicContent) summary.dynamicSels.push(base);
                  else summary.condStaticRules.push({ sel: base, text: condStaticText, pos });
                }
              }
            }
            if (rule.cssRules) {
              const nextCond = inConditional || (rule.type !== 1 && !isLayerBlockRule(rule));
              walkRules(rule.cssRules, fullSel, nextCond, depth + 1);
            }
          }
        };
        walkRules(rules, '');
        cssSheetCache.set(sheet, summary);
        return summary;
      };
      for (const sheet of sheets) {
        const s = analyzeSheet(sheet);
        if (s.opaque) { state.cssOpaque = true; state.opaqueRoots.add(root); }
        if (s.cross) state.cssMayCrossElements = true;
        if (s.partDynamic) state.partDynamicRoots.add(root);
        if (s.slottedDynamic) state.slottedDynamicRoots.add(root);
        for (const name of s.unsafeKeyframes) { state.unsafeKeyframes.add(name); state.benignKeyframes.delete(name); }
        for (const name of s.benignKeyframes) { if (!state.unsafeKeyframes.has(name)) state.benignKeyframes.add(name); }
        for (const sel of s.dynamicSels) rootDynamicSels.push(sel);
        for (const rule of s.condStaticRules) rootCondStatic.push(rule);
      }
    };
    // Check whether an element or pseudo-element style actually applies an unsafe `@keyframes` animation (never tainting unrelated labels merely because an unused `@keyframes` declaration exists elsewhere in the stylesheet, Round 37 P2-3).
    const hasUnsafeAnimName = (styleObj) => {
      const names = String(styleObj?.animationName ?? '').trim();
      if (!names || names === 'none') return false;
      for (const rawName of names.split(',')) {
        const nm = rawName.trim();
        if (!nm || nm === 'none') continue;
        if (state.unsafeKeyframes.has(nm) || !state.benignKeyframes.has(nm)) return true;
      }
      return false;
    };
    // Classify verified static pseudo-element text with per-phase caching and branch-contained CSS match limits (Round 18 P1-3, Round 19 P2-2, Round 24 P2-5, Round 36 P2-3, Round 37 P2-2, P2-3).
    const inspectGeneratedContent = (el, hashFn = null, onStaticText = null, onAfterStaticText = null) => {
      if (!el || el.nodeType !== 1) return false;
      if (Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
      if (state.dynamicSelsTruncated) { state.cssOpaque = true; return true; }
      const root = el.getRootNode?.() ?? document;
      analyzeRootCss(root);
      // Treat incomplete CSS inspection (opaque cross-origin sheets, `@import`, or exhausted CSS rule/work/time budgets) as an unresolved classification dependency on text controls inside that root even when `content` is currently `none` (Round 38 P1-3).
      if (state.opaqueRoots.has(root)) return true;
      let entry = state.genContentCache?.get(el);
      if (!entry) {
        entry = { tainted: false, hashPart: '', beforeTexts: [], afterTexts: [] };
        // Account explicitly for cross-boundary CSS dependencies: ancestor `::part(...)` / opaque sheets styling shadow parts, and shadow-root `::slotted(...)` / opaque sheets styling slotted nodes (Round 42 P1-1).
        if (root !== document && root.nodeType === 11 && el.hasAttribute?.('part')) {
          let ancRoot = root.host?.getRootNode?.() ?? null;
          let ancHops = 0;
          while (ancRoot && ++ancHops <= 64) {
            analyzeRootCss(ancRoot);
            if (state.opaqueRoots.has(ancRoot) || state.partDynamicRoots.has(ancRoot)) {
              entry.tainted = true;
              break;
            }
            ancRoot = ancRoot.host?.getRootNode?.() ?? null;
          }
          if (ancHops > 64) entry.tainted = true;
        }
        if (!entry.tainted && el.assignedSlot) {
          let slotCur = el.assignedSlot;
          let slotHops = 0;
          while (slotCur && ++slotHops <= 64) {
            const slotRoot = slotCur.getRootNode?.();
            if (slotRoot) {
              analyzeRootCss(slotRoot);
              if (state.opaqueRoots.has(slotRoot) || state.slottedDynamicRoots.has(slotRoot)) {
                entry.tainted = true;
                break;
              }
            }
            slotCur = slotCur.assignedSlot;
          }
          if (slotHops > 64) entry.tainted = true;
        }
        const dynSels = !entry.tainted ? state.dynamicContentSelectors.get(root) : null;
        if (dynSels && dynSels.length > 0 && typeof el.matches === 'function') {
          for (const sel of dynSels) {
            if (++state.cssMatchCount > CSS_MATCH_MAX) { entry.tainted = true; break; }
            if ((state.cssMatchCount & 63) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
            try { if (el.matches(sel)) { entry.tainted = true; break; } } catch { entry.tainted = true; break; }
          }
        }
        if (!entry.tainted) {
          const seenStatic = new Set();
          const recordStatic = (pos, text) => {
            if (!text) return;
            const key = `${pos}:${text}`;
            if (seenStatic.has(key)) return;
            seenStatic.add(key);
            if (pos === 'after') entry.afterTexts.push(text);
            else entry.beforeTexts.push(text);
          };
          const condStatic = state.conditionalStaticRules.get(root);
          let elAnimChecked = false;
          let elAnimUnsafe = false;
          const checkElAnim = () => {
            if (elAnimChecked) return elAnimUnsafe;
            elAnimChecked = true;
            if (typeof globalThis.getComputedStyle !== 'function') return false;
            try { elAnimUnsafe = hasUnsafeAnimName(globalThis.getComputedStyle(el)); } catch { elAnimUnsafe = true; }
            return elAnimUnsafe;
          };
          if (condStatic && condStatic.length > 0 && typeof el.matches === 'function') {
            for (const rule of condStatic) {
              if (++state.cssMatchCount > CSS_MATCH_MAX) { entry.tainted = true; break; }
              if ((state.cssMatchCount & 63) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
              let matchedRule = false;
              try { matchedRule = Boolean(el.matches(rule.sel)); } catch { entry.tainted = true; break; }
              if (matchedRule) {
                if (checkElAnim() || rule.text.length > 128) { entry.tainted = true; break; }
                entry.hashPart += `\x1econd:${rule.pos}=${rule.text}`;
                recordStatic(rule.pos, rule.text);
              }
            }
          }
          if (!entry.tainted && typeof globalThis.getComputedStyle === 'function') {
            for (const pseudo of ['::before', '::after', '::marker']) {
              try {
                const pStyle = globalThis.getComputedStyle(el, pseudo);
                const raw = pStyle?.content;
                if (typeof raw !== 'string' || !raw || raw === 'none' || raw === 'normal') continue;
                // Reject oversized, animated, or dynamic generated content BEFORE retaining or hashing customer text (Round 38 P2-5).
                if (raw.length > 128 || checkElAnim() || hasUnsafeAnimName(pStyle) || isDynamicCssContent(raw)) {
                  entry.tainted = true;
                  break;
                }
                entry.hashPart += `\x1e${pseudo}=${raw}`;
                recordStatic(pseudo === '::after' ? 'after' : 'before', extractStaticCssText(raw));
              } catch {
                entry.tainted = true;
                break;
              }
            }
          }
        }
        if (entry.tainted) {
          entry.hashPart = '';
          entry.beforeTexts.length = 0;
          entry.afterTexts.length = 0;
        }
        state.genContentCache?.set(el, entry);
      }
      if (entry.tainted) return true;
      if (hashFn && entry.hashPart) hashFn(entry.hashPart);
      for (const txt of entry.beforeTexts) {
        if (typeof onStaticText === 'function' && onStaticText(txt) === false) return true;
      }
      for (const txt of entry.afterTexts) {
        if (typeof onAfterStaticText === 'function') {
          if (onAfterStaticText(txt) === false) return true;
        } else if (typeof onStaticText === 'function') {
          if (onStaticText(txt) === false) return true;
        }
      }
      return false;
    };
    // Composed label traversal entering shadow roots and slots, excluding subject/nested control values, preserving word boundaries, classifying verified static generated content with normal secret-name rules while conservatively redacting dynamic/unobservable generated content, matching only whole bounded labels, and separating primary field identity from contextual `aria-describedby` help text (Round 10 P1-2, P2-3, Round 14 P1-2, Round 18 P1-3, P2-5, Round 19 P2-2, Round 20 P2-3, Round 24 P2-5).
    const labelInfo = (el, trackDeps = false, needHash = true, ordinaryFromAttr = false, ordinaryAddressFromAttr = false) => {
      const { primaryTargets, descTargets, groupTargets, groupLabelEls, truncated } = labelTargetsOf(el);
      if (truncated) return { tainted: true, matched: true, isOrdinary: false, hash: '' };
      let h = 0x811c9dc5;
      const hashPiece = (piece) => {
        for (let i = 0; i < piece.length; i++) { h ^= piece.charCodeAt(i); h = Math.imul(h, 0x01000193); }
      };
      let matched = false;
      if (inspectGeneratedContent(el, needHash ? hashPiece : null, (txt) => {
        if (isPrimaryTextSecret(txt)) matched = true;
        return true;
      })) matched = true;
      const walkGroup = (groupTargets, matcher, allowPassiveCardOrdinary = false) => {
        const inlineMatcher = allowPassiveCardOrdinary ? strongDescRe : matcher;
        let totalChars = 0;
        let buf = '';
        let sepBuf = '';
        let groupMatched = false;
        let collectText = !(matched && !needHash);
        const feed = (piece, sep = false) => {
          if (!piece || !collectText) return true;
          if (totalChars + piece.length > LABEL_TEXT_MAX) return false;
          totalChars += piece.length;
          if (needHash) hashPiece(piece);
          buf += piece;
          sepBuf += sep && sepBuf && !/\s$/.test(sepBuf) && !/^\s/.test(piece) ? ` ${piece}` : piece;
          return true;
        };
        const feedBoundary = (rendered) => {
          if (!collectText) return true;
          if (needHash) hashPiece('\x1f');
          if (rendered && totalChars > 0) return feed(' ', false);
          if (sepBuf && !/\s$/.test(sepBuf)) sepBuf += ' ';
          return true;
        };
        const seen = new Set();
        let enqueued = state.budget;
        const pushStack = (stack, item) => {
          if (++enqueued > maxNodes || ((enqueued & 63) === 0 && Date.now() > state.phaseDeadlineAt)) {
            state.overflow = true;
            return false;
          }
          stack.push(item);
          return true;
        };
        for (const t of groupTargets) {
          if (state.overflow) return { tainted: true, matched: true, buf: '', sepBuf: '' };
          if (trackDeps) registerLabelDep(t, el);
          if (state.markedAncestors.has(t) || hasMarkedAncestor(t) || isMarked(t)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
          if (totalChars > 0 && !feedBoundary(true)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
          const stack = [];
          if (!pushStack(stack, t)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
          while (stack.length && !state.overflow) {
            const cur = stack.pop();
            if (!cur) continue;
            if (typeof cur.__impeccableAfterText === 'string') {
              if (!step()) break;
              if (collectText && !feed(cur.__impeccableAfterText, true)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
              continue;
            }
            if (seen.has(cur) || !step()) continue;
            seen.add(cur);
            if (isMarked(cur) || state.markedAncestors.has(cur) || hasMarkedAncestor(cur)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
            if (cur === el) continue;
            if (isHiddenInput(cur)) {
              if (trackDeps) registerLabelDep(cur, el);
              continue;
            }
            // Embedded value-bearing controls inside a label contribute `.value` to W3C AccName without firing MutationObserver: treat as unresolved and redact without reading `.value` (Round 41 P1-1).
            if (isValueBearingControl(cur)) {
              if (trackDeps) registerLabelDep(cur, el);
              return { tainted: true, matched: true, buf: '', sepBuf: '' };
            }
            if (trackDeps) registerLabelDep(cur, el);
            if (cur.nodeType === 3) {
              if (!collectText) continue;
              const len = typeof cur.length === 'number' ? cur.length : String(cur.nodeValue ?? '').length;
              if (totalChars + len > LABEL_TEXT_MAX) return { tainted: true, matched: true, buf: '', sepBuf: '' };
              const piece = typeof cur.substringData === 'function' ? cur.substringData(0, len) : String(cur.nodeValue ?? '');
              if (!feed(piece, true)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
            } else if (cur.nodeType === 1) {
              if (!hasObservableCustomGroupName(cur)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
              if (cur !== t && !feedBoundary(isBlockBoundary(cur))) return { tainted: true, matched: true, buf: '', sepBuf: '' };
              const nested = collectAriaRefs(cur, trackDeps ? el : null);
              if (nested.truncated) return { tainted: true, matched: true, buf: '', sepBuf: '' };
              for (let i = nested.refs.length - 1; i >= 0; i--) {
                const refEl = nested.refs[i];
                if (refEl && !seen.has(refEl) && !pushStack(stack, refEl)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
              }
              const afterTexts = [];
              if (collectText) {
                let genOverflow = false;
                if (inspectGeneratedContent(cur, needHash ? hashPiece : null, (txt) => {
                  if (!feed(txt, true)) { genOverflow = true; return false; }
                  return true;
                }, (txt) => {
                  afterTexts.push(txt);
                  return true;
                })) {
                  if (genOverflow) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  groupMatched = true;
                  if (!needHash) collectText = false;
                }
                for (let ai = afterTexts.length - 1; ai >= 0; ai--) {
                  if (!pushStack(stack, { __impeccableAfterText: afterTexts[ai] })) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                }
                for (const k of ['aria-label', 'title', 'aria-description']) {
                  const a = readAttr(cur, k);
                  if (a.overflow) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  if (a.value) {
                    if (!groupMatched && matchesBoundedText(a.value, inlineMatcher)) { groupMatched = true; if (!needHash) collectText = false; }
                    if (!feed(` ${a.value} `, true)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  }
                }
                if (cur.tagName === 'IMG') {
                  const altAttr = readAttr(cur, 'alt');
                  if (altAttr.overflow) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  if (altAttr.value) {
                    if (!groupMatched && matchesBoundedText(altAttr.value, inlineMatcher)) { groupMatched = true; if (!needHash) collectText = false; }
                    if (!feed(` ${altAttr.value} `, true)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  }
                }
                if (groupMatched && !trackDeps && !needHash) return { tainted: false, matched: true, buf, sepBuf };
              }
              if (cur.tagName === 'SLOT' && typeof cur.assignedNodes === 'function') {
                const slotRoot = cur.getRootNode?.();
                // Manual slot assignment can mutate composed trees via `HTMLSlotElement.assign()` while page listeners suppress `slotchange`: conservatively redact dependent controls (Round 32 P1-1).
                if (slotRoot?.nodeType === 11 && slotRoot.slotAssignment === 'manual') return { tainted: true, matched: true, buf: '', sepBuf: '' };
                const slotHost = slotRoot?.host;
                if (trackDeps && slotHost) registerLabelDep(slotHost, el);
                const assigned = cur.assignedNodes({ flatten: true });
                if (assigned.length > 0) {
                  if (assigned.length > maxNodes - enqueued) { state.overflow = true; return { tainted: true, matched: true, buf: '', sepBuf: '' }; }
                  if (!feedBoundary(false)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  for (let i = assigned.length - 1; i >= 0; i--) {
                    const node = assigned[i];
                    if (trackDeps) {
                      registerLabelDep(node, el);
                      if (node?.parentElement) registerLabelDep(node.parentElement, el);
                    }
                    if (!pushStack(stack, node)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  }
                  continue;
                }
              }
              if (cur.shadowRoot) {
                if (cur.shadowRoot.slotAssignment === 'manual') return { tainted: true, matched: true, buf: '', sepBuf: '' };
                if (trackDeps) {
                  state.hadOpenShadow.add(cur);
                  observeRoot(cur.shadowRoot);
                  registerLabelDep(cur.shadowRoot, el);
                }
                if (!feedBoundary(false)) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                const srKids = cur.shadowRoot.childNodes;
                if (srKids && srKids.length > 0) {
                  if (srKids.length > maxNodes - enqueued) { state.overflow = true; return { tainted: true, matched: true, buf: '', sepBuf: '' }; }
                  for (let i = srKids.length - 1; i >= 0; i--) {
                    if (!pushStack(stack, srKids[i])) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                  }
                }
                continue;
              }
              const kids = cur.childNodes;
              if (kids && kids.length > 0) {
                if (kids.length > maxNodes - enqueued) { state.overflow = true; return { tainted: true, matched: true, buf: '', sepBuf: '' }; }
                for (let i = kids.length - 1; i >= 0; i--) {
                  if (!pushStack(stack, kids[i])) return { tainted: true, matched: true, buf: '', sepBuf: '' };
                }
              }
            }
          }
          if (state.overflow) return { tainted: true, matched: true, buf: '', sepBuf: '' };
        }
        if (!groupMatched) {
          const checkNorm = allowPassiveCardOrdinary ? isPrimaryNormSecret : (nv) => matcher.test(nv);
          if ((buf && checkNorm(norm(buf))) || (sepBuf && checkNorm(norm(sepBuf)))) groupMatched = true;
        }
        return { tainted: false, matched: groupMatched, buf, sepBuf };
      };
      const primRes = walkGroup(primaryTargets, re, true);
      if (primRes.tainted) return { tainted: true, matched: true, isOrdinary: false, isOrdinaryAddress: false, hash: '' };
      if (primRes.matched) matched = true;
      const isOrdPrimBuf = (txt, allowPersonName) => {
        if (!txt || txt.length > 200) return false;
        const nv = norm(txt);
        return Boolean(isOrdinaryNorm(nv, allowPersonName) || isPassiveCardOrdinaryNorm(nv));
      };
      const isOrdinary = Boolean(!matched && (ordinaryFromAttr || isOrdPrimBuf(primRes.buf, true) || isOrdPrimBuf(primRes.sepBuf, true)));
      // Separate descriptive help text from payment-group identity: address/postal fields keep passive payment-group exemption while person-name fields ("Full name") inside a "Credit card" fieldset still redact as cardholder names (Round 29 P1-2).
      const isOrdinaryAddress = Boolean(!matched && (ordinaryAddressFromAttr || isOrdPrimBuf(primRes.buf, false) || isOrdPrimBuf(primRes.sepBuf, false)));
      const descMatcher = isOrdinary ? strongDescRe : re;
      const groupMatcher = isOrdinaryAddress ? strongDescRe : re;
      if (descTargets.length > 0) {
        if (needHash) hashPiece('\x1d');
        const descRes = walkGroup(descTargets, descMatcher);
        if (descRes.tainted) return { tainted: true, matched: true, isOrdinary: false, isOrdinaryAddress: false, hash: '' };
        if (descRes.matched) matched = true;
      }
      if (groupLabelEls.length > 0 || groupTargets.length > 0) {
        if (needHash) hashPiece('\x1c');
        for (const gEl of groupLabelEls) {
          if (trackDeps) registerGroupDep(gEl, el);
          const a = readAttr(gEl, 'aria-label');
          if (a.overflow) return { tainted: true, matched: true, isOrdinary: false, isOrdinaryAddress: false, hash: '' };
          if (a.value) {
            if (needHash) hashPiece(a.value);
            if (!matched && matchesBoundedText(a.value, groupMatcher)) matched = true;
          }
        }
        if (groupTargets.length > 0) {
          const grpRes = walkGroup(groupTargets, groupMatcher);
          if (grpRes.tainted) return { tainted: true, matched: true, isOrdinary: false, isOrdinaryAddress: false, hash: '' };
          if (grpRes.matched) matched = true;
        }
      }
      return { tainted: false, matched, isOrdinary, isOrdinaryAddress, hash: (h >>> 0).toString(16) };
    };
    // Single primary-attribute classifier shared by `isSecretEl` and `sigOf`: distinguishes specific secret identifiers (always secret) from broad payment-prefixed `name`/`id` attributes (e.g. `payment_card_postal_code`, resolved when an explicit ordinary address/postal label is present, Round 22 P2-4, Round 29 P2-3).
    const inspectPrimaryAttrs = (el) => {
      let ordinary = false;
      let ordinaryAddress = false;
      let broadCardIdent = false;
      for (const k of ['name', 'id', 'placeholder', 'aria-label']) {
        const a = readAttr(el, k);
        if (a.overflow) return { secret: true, ordinary: false, ordinaryAddress: false, broadCardIdent: false };
        if (a.value) {
          if (k === 'name' || k === 'id') {
            if (matchesBoundedText(a.value, strongDescRe)) return { secret: true, ordinary: false, ordinaryAddress: false, broadCardIdent: false };
            if (matchesBoundedText(a.value, re)) broadCardIdent = true;
          } else if (isPrimaryTextSecret(a.value)) {
            return { secret: true, ordinary: false, ordinaryAddress: false, broadCardIdent: false };
          }
          if (k !== 'id') {
            if (isOrdinaryText(a.value, true)) ordinary = true;
            if (isOrdinaryText(a.value, false)) ordinaryAddress = true;
          }
        }
      }
      return { secret: false, ordinary, ordinaryAddress, broadCardIdent };
    };
    const isSecretEl = (el, trackDeps = false, forceTextLike = false) => {
      if (el?.nodeType !== 1) return false;
      // Short-circuit on marked elements and descendants before inspecting attributes or labels (Round 6 P2-3).
      if (isMarked(el) || hasMarkedAncestor(el)) return true;
      if (el.tagName === 'INPUT' && getShort(el, 'type') === 'password') return true;
      const ac = readAttr(el, 'autocomplete');
      if (ac.overflow) return true;
      const tokens = ac.value.toLowerCase().split(/\s+/);
      if (tokens.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return true;
      const classifyAsText = forceTextLike
        ? (el.tagName === 'INPUT' ? isTextLike(el) : true)
        : (isField(el) && isTextLike(el));
      if (classifyAsText) {
        // Conservatively redact `:defined` custom text-like controls ONLY when their accessible semantics are not overridden by observable DOM `role` + `aria-label`/`aria-labelledby` + `aria-description`/`aria-describedby` (Round 21 P1-1, Round 24 P2-4).
        if (!hasObservableCustomSemantics(el)) return true;
        const primary = inspectPrimaryAttrs(el);
        if (primary.secret) return true;
        const info = labelInfo(el, trackDeps, false, primary.ordinary, primary.ordinaryAddress);
        if (info.tainted || info.matched) return true;
        if (primary.broadCardIdent && !(info.isOrdinaryAddress || primary.ordinaryAddress)) return true;
        const descMatcher = (info.isOrdinary || primary.ordinary) ? strongDescRe : re;
        for (const k of ['title', 'aria-description']) {
          const a = readAttr(el, k);
          if (a.overflow || (a.value && matchesBoundedText(a.value, descMatcher))) return true;
        }
      }
      return false;
    };
    // Retain a streaming fixed-width hash rather than raw label text, fail closed on oversized attributes, and short-circuit explicit secret types/autocomplete/markers BEFORE reading or hashing other attributes (P2-5, Round 6 P2-3, Round 9 P1-1, Round 23 P2-4).
    const sigOf = (el, trackDeps = false) => {
      if (isMarked(el) || hasMarkedAncestor(el)) return 'tainted';
      if (el.tagName === 'INPUT' && getShort(el, 'type') === 'password') return 'tainted';
      const ac = readAttr(el, 'autocomplete');
      if (ac.overflow) return 'tainted';
      const acTokens = ac.value.toLowerCase().split(/\s+/);
      if (acTokens.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return 'tainted';
      const fieldTextLike = isField(el) && isTextLike(el);
      if (fieldTextLike && !hasObservableCustomSemantics(el)) return 'tainted';
      const primary = (!isField(el) || isTextLike(el)) ? inspectPrimaryAttrs(el) : { secret: false, ordinary: false, ordinaryAddress: false, broadCardIdent: false };
      if (primary.secret) return 'tainted';
      const info = labelInfo(el, trackDeps, true, primary.ordinary, primary.ordinaryAddress);
      if (info.tainted || ((info.matched || (primary.broadCardIdent && !(info.isOrdinaryAddress || primary.ordinaryAddress))) && (!isField(el) || isTextLike(el)))) return 'tainted';
      const parts = [];
      for (const k of watchAttrs) {
        if (!el.hasAttribute(k)) { parts.push(''); continue; }
        const a = readAttr(el, k);
        if (a.overflow) return 'tainted';
        parts.push(`${k}=${a.value.toLowerCase()}`);
      }
      const definedBit = isCustomEl(el) ? (isDefinedCustomEl(el) ? 1 : 0) : 0;
      const idlBits = `${el.ariaLabelledByElements?.length ?? 0}:${el.ariaDescribedByElements?.length ?? 0}`;
      return hash32(`${parts.join('\0')}\0${definedBit}\0${idlBits}\0${info.matched ? 1 : 0}\0${info.hash}`);
    };
    const composedParent = (node) => node?.assignedSlot ?? node?.parentNode ?? node?.host ?? null;
    const flagLabelAncestors = (node) => {
      let cur = node;
      let hops = 0;
      while (cur && ++hops <= 200 && !state.overflow && !state.invalidated) {
        const deps = state.labelDeps.get(cur);
        if (deps) for (const f of deps) if (!addFlag(state.mutated, f)) return;
        if (cur.nodeType === 1 && cur.tagName === 'LABEL') {
          if (cur.control) addFlag(state.mutated, cur.control);
          else for (const f of state.fields) if (!addFlag(state.mutated, f)) return;
        }
        cur = composedParent(cur);
      }
      if (hops > 200) state.invalidated = true;
    };
    const subtreeSensitive = (root) => {
      if (!root) return false;
      if (isMarked(root) || state.secret.has(root) || state.markedWrappers.has(root) || state.labelDeps.has(root) || state.observedControls.has(root)) return true;
      if (root.nodeType !== 1) return false;
      if (root.shadowRoot || isField(root) || isCustomEl(root) || root.tagName === 'LABEL' || root.tagName === 'TITLE' || root.tagName === 'STYLE' || root.tagName === 'LINK') return true;
      const stack = [root];
      let seenCount = 0;
      while (stack.length) {
        if (++seenCount > 256) return true;
        const cur = stack.pop();
        if (!cur || cur.nodeType !== 1) continue;
        if (isMarked(cur) || cur.shadowRoot || isField(cur) || isCustomEl(cur) || cur.tagName === 'LABEL' || cur.tagName === 'TITLE' || cur.tagName === 'STYLE' || cur.tagName === 'LINK' || state.secret.has(cur) || state.markedWrappers.has(cur) || state.labelDeps.has(cur) || state.observedControls.has(cur)) return true;
        for (let c = cur.firstElementChild; c; c = c.nextElementSibling) stack.push(c);
      }
      return false;
    };
    const watchAttrSet = new Set([...mainWatchAttrs, ...idWatchAttrs]);
    const isLabelOrControlAncestor = (node) => {
      if (!node) return true;
      if (node === document || node === document.documentElement || node === document.body) return true;
      if (state.labelDeps.has(node) || state.labelAncestors.has(node) || state.depAncestors.has(node) || state.observedControls.has(node)) return true;
      if (node.nodeType === 1 && (isField(node) || isCustomEl(node) || node.tagName === 'LABEL' || node.tagName === 'TITLE' || node.tagName === 'STYLE' || node.tagName === 'LINK')) return true;
      return false;
    };
    // Scope non-watched visual attribute mutations (`style`/`class`/etc.) to affected classification dependencies instead of permanently withholding unrelated page content (Round 26 P2-3).
    const flagNonWatchedTarget = (target) => {
      if (state.observedControls.size === 0) return;
      if (!target || state.cssMayCrossElements || state.cssOpaque || target === document || target === document.documentElement || target === document.body || (target.nodeType === 1 && (target.tagName === 'STYLE' || target.tagName === 'LINK'))) {
        for (const ctrl of state.observedControls) if (!addFlag(state.mutated, ctrl)) return;
        return;
      }
      const affected = state.depAncestors.get(target);
      if (affected?.size) {
        for (const ctrl of affected) if (!addFlag(state.mutated, ctrl)) return;
        return;
      }
      if (target.nodeType === 1) {
        if (target.tagName === 'TITLE') { state.rootTitleSecret = true; return; }
        if (target.tagName === 'LABEL') {
          if (target.control) addFlag(state.mutated, target.control);
          return;
        }
        if (isField(target) || isCustomEl(target)) addFlag(state.mutated, target);
      }
    };
    const hasUnflaggedNonWatchedTarget = (target) => {
      if (state.observedControls.size === 0) return false;
      const unflagged = (ctrl) => !state.flagged?.has(ctrl) && !state.secret.has(ctrl);
      if (!target || state.cssMayCrossElements || state.cssOpaque || target === document || target === document.documentElement || target === document.body || (target.nodeType === 1 && (target.tagName === 'STYLE' || target.tagName === 'LINK'))) {
        for (const ctrl of state.observedControls) if (unflagged(ctrl)) return true;
        return false;
      }
      const affected = state.depAncestors.get(target);
      if (affected?.size) {
        for (const ctrl of affected) if (unflagged(ctrl)) return true;
        return false;
      }
      if (target.nodeType === 1) {
        if (target.tagName === 'TITLE') return true;
        if (target.tagName === 'LABEL') return Boolean(!target.control || unflagged(target.control));
        if (isField(target) || isCustomEl(target)) return unflagged(target);
      }
      return false;
    };
    const isSensitiveMutation = (rec) => {
      if (!rec) return true;
      if (rec.target && (isMarked(rec.target) || hasMarkedAncestor(rec.target) || state.markedAncestors.has(rec.target) || state.secret.has(rec.target) || state.markedWrappers.has(rec.target))) return true;
      // Watched classification/marking/label attributes and non-watched attributes when cross-element CSS selectors cannot be excluded or on labels/controls/document ancestors prohibit history-free retries (Round 13 P1-1, Round 17 P2-3, Round 18 P1-2).
      if (rec.type === 'attributes') return Boolean(watchAttrSet.has(rec.attributeName) || state.cssMayCrossElements || isLabelOrControlAncestor(rec.target));
      if (rec.type === 'characterData') {
        let cur = rec.target;
        let hops = 0;
        while (cur && ++hops <= 200) {
          if (state.labelDeps.has(cur)) return true;
          if (cur.nodeType === 1 && (cur.tagName === 'TITLE' || cur.tagName === 'LABEL' || cur.tagName === 'STYLE' || isField(cur) || state.observedControls.has(cur) || isCustomEl(cur))) return true;
          cur = composedParent(cur);
        }
        return hops > 200;
      }
      if (rec.type === 'childList') {
        if (state.cssMayCrossElements && state.observedControls.size > 0) return true;
        if (rec.target && (state.labelDeps.has(rec.target) || state.observedControls.has(rec.target) || (rec.target.nodeType === 1 && (rec.target.tagName === 'TITLE' || rec.target.tagName === 'LABEL' || rec.target.tagName === 'STYLE' || isField(rec.target) || isCustomEl(rec.target))))) return true;
        for (const n of rec.addedNodes ?? []) if (subtreeSensitive(n)) return true;
        for (const n of rec.removedNodes ?? []) if (subtreeSensitive(n)) return true;
      }
      return false;
    };
    const onMutation = (records) => {
      if (state.checking) {
        for (const rec of records) {
          if (state.overflow || (state.invalidated && state.unsafeToRetry)) return;
          if (state.invalidated) {
            if (isSensitiveMutation(rec)) { state.unsafeToRetry = true; return; }
            continue;
          }
          if (rec.type === 'attributes' && rec.target?.nodeType === 1) {
            if (rec.attributeName === 'slot' || rec.attributeName === 'aria-owns') {
              state.invalidated = true;
              state.unsafeToRetry = true;
              return;
            }
            if (rec.attributeName === 'id') {
              const curId = rec.target.getAttribute?.('id') ?? '';
              if ((curId && state.ownsIds.has(curId)) || (rec.oldValue && state.ownsIds.has(rec.oldValue))) {
                state.invalidated = true;
                state.unsafeToRetry = true;
                return;
              }
            }
            if (!watchAttrSet.has(rec.attributeName)) {
              if (hasUnflaggedNonWatchedTarget(rec.target)) {
                state.invalidated = true;
                state.unsafeToRetry = true;
                return;
              }
              continue;
            }
            if (rec.attributeName !== 'slot' && rec.attributeName !== 'aria-owns' && rec.attributeName !== 'id' && rec.attributeName !== 'for' && isField(rec.target) && state.flagged?.has(rec.target)) continue;
          }
          if (rec.type === 'characterData') {
            // During `checking`, the AX tree is already captured; only characterData inside a label dependency, `<label>`, `<title>`, or unflagged field can change classification (Round 10 P2-4).
            let cur = rec.target;
            let hops = 0;
            let unsafe = false;
            while (cur && ++hops <= 200) {
              const deps = state.labelDeps.get(cur);
              if (deps?.size) { for (const f of deps) if (!state.flagged?.has(f)) { unsafe = true; break; } if (unsafe) break; }
              if (cur.nodeType === 1) {
                if (cur.tagName === 'TITLE') { unsafe = true; break; }
                if (cur.tagName === 'LABEL' && (!cur.control || !state.flagged?.has(cur.control))) { unsafe = true; break; }
                if ((isField(cur) || state.observedControls.has(cur)) && !state.flagged?.has(cur)) { unsafe = true; break; }
              }
              cur = composedParent(cur);
            }
            if (hops <= 200 && !unsafe) continue;
          }
          // Any childList/reparenting, wrapper, CSS-selector attribute, or unflagged-field mutation while checks run invalidates the read (P1-1, Round 16 P1-2).
          state.invalidated = true;
          if (isSensitiveMutation(rec)) { state.unsafeToRetry = true; return; }
        }
        return;
      }
      for (const rec of records) {
        if (state.overflow || (state.invalidated && state.unsafeToRetry)) return;
        if (state.invalidated) {
          if (isSensitiveMutation(rec)) { state.unsafeToRetry = true; return; }
          continue;
        }
        flagLabelAncestors(rec.target);
        if (rec.type === 'attributes' && rec.target?.nodeType === 1) {
          if (rec.attributeName === 'slot' || rec.attributeName === 'aria-owns') {
            state.invalidated = true;
            state.unsafeToRetry = true;
            return;
          }
          if (rec.attributeName === 'id') {
            const curId = rec.target.getAttribute?.('id') ?? '';
            if ((curId && state.ownsIds.has(curId)) || (rec.oldValue && state.ownsIds.has(rec.oldValue))) {
              state.invalidated = true;
              state.unsafeToRetry = true;
              return;
            }
          }
          if (!watchAttrSet.has(rec.attributeName)) {
            // Scope non-watched visual updates to affected controls (or all controls when cross-element/opaque CSS prevents isolating dependencies) while keeping independently verified non-control content readable (Round 26 P2-3).
            flagNonWatchedTarget(rec.target);
            continue;
          }
          if (rec.attributeName === 'data-impeccable-secret-field' || rec.attributeName === 'data-impeccable-secret-maybe') {
            if (!isField(rec.target)) {
              state.invalidated = true;
              state.unsafeToRetry = true;
              return;
            }
          }
          addFlag(state.mutated, rec.target);
          if (rec.attributeName === 'aria-label' || rec.attributeName === 'aria-labelledby' || rec.attributeName === 'role') {
            const gDeps = state.groupDeps.get(rec.target);
            if (gDeps) for (const f of gDeps) if (!addFlag(state.mutated, f)) return;
          }
          if (rec.attributeName === 'id' || rec.attributeName === 'for') {
            const curId = rec.target.getAttribute?.(rec.attributeName) ?? '';
            for (const key of [curId, rec.oldValue ?? '']) {
              const deps = key ? state.idDeps.get(key) : null;
              if (deps) for (const f of deps) if (!addFlag(state.mutated, f)) return;
            }
            if (rec.target.tagName === 'LABEL' && rec.target.control) addFlag(state.mutated, rec.target.control);
          }
        } else if (rec.type === 'childList') {
          // Any structural mutation (element or text-node move/add/remove) during the snapshot window invalidates the read so former secret ancestry can never be lost (Round 6 P1-1).
          // Mutations touching marked wrappers, shadow hosts, or fields are marked `unsafeToRetry` so auto-retry can never read a reparented secret on a subsequent attempt (Round 11).
          state.invalidated = true;
          if (isSensitiveMutation(rec)) { state.unsafeToRetry = true; return; }
        }
      }
    };
    const ANIM_META_KEYS = new Set(['offset', 'computedOffset', 'easing', 'composite']);
    const isContentAffectingAnim = (anim) => {
      if (!anim || anim.playState === 'idle') return false;
      const eff = anim.effect;
      if (!eff) return true;
      if (eff.pseudoElement === '::before' || eff.pseudoElement === '::after' || eff.pseudoElement === '::marker') return true;
      try {
        const kfs = eff.getKeyframes?.();
        if (!Array.isArray(kfs) || kfs.length === 0) return true;
        let hasStandardProp = false;
        for (const kf of kfs) {
          if (!kf || typeof kf !== 'object') continue;
          for (const k of Object.keys(kf)) {
            if (ANIM_META_KEYS.has(k)) continue;
            if (k === 'content' || k.startsWith('--')) return true;
            hasStandardProp = true;
          }
        }
        // Keyframes with no visible standard CSS properties may animate unregistered custom properties (`--*`) consumed by `::before`/`::after` `content: var(...)` (Round 17 P1-1).
        return !hasStandardProp;
      } catch {
        return true;
      }
    };
    // Inspect active Web Animations across document + open shadow roots without unsupported CDP Animation commands or playback-rate mutation, covering direct control targets and full dependency ancestors (Round 17 P1-1, P2-6, Round 29 P1-1).
    const affectedControlsForAnimTarget = (target) => {
      if (!target || state.cssMayCrossElements || state.cssOpaque || target === document || target === document.documentElement || target === document.body) {
        return state.observedControls;
      }
      const out = new Set();
      if (state.observedControls.has(target)) out.add(target);
      const depSet = state.depAncestors.get(target);
      if (depSet) for (const ctrl of depSet) out.add(ctrl);
      const lblSet = state.labelDeps.get(target);
      if (lblSet) for (const ctrl of lblSet) out.add(ctrl);
      return out;
    };
    const checkAnimations = (phase) => {
      if (state.observedControls.size === 0) return;
      for (const root of observedRoots) {
        if (typeof root?.getAnimations !== 'function') continue;
        let anims;
        try { anims = root.getAnimations(); } catch { state.invalidated = true; state.unsafeToRetry = true; return; }
        for (const anim of anims ?? []) {
          if (!isContentAffectingAnim(anim)) continue;
          const target = anim.effect?.target ?? null;
          const affected = affectedControlsForAnimTarget(target);
          if (phase === 'arm') {
            state.animatedAnims.add(anim);
            for (const ctrl of affected) addFlag(state.secret, ctrl);
          } else {
            // In `seal`, any newly started content-affecting animation or any active one still targeting an unflagged control/label/ancestor fails closed without retry.
            const alreadySeen = state.animatedAnims.has(anim);
            if (!alreadySeen) { state.invalidated = true; state.unsafeToRetry = true; return; }
            for (const ctrl of affected) {
              if (!state.flagged?.has(ctrl) && !state.secret.has(ctrl)) {
                state.invalidated = true;
                state.unsafeToRetry = true;
                return;
              }
            }
          }
        }
      }
    };
    state.checkAnimations = checkAnimations;
    const ANIM_EVENTS = ['animationstart', 'animationiteration', 'animationend', 'animationcancel', 'transitionrun', 'transitionstart', 'transitionend', 'transitioncancel'];
    const hasUnflaggedAnimDependent = (target) => {
      const affected = affectedControlsForAnimTarget(target);
      for (const ctrl of affected) {
        if (!state.flagged?.has(ctrl) && !state.secret.has(ctrl)) return true;
      }
      return false;
    };
    const onAnimEvent = (ev) => {
      if (state.observedControls.size === 0) return;
      const pseudo = String(ev?.pseudoElement ?? '');
      if (pseudo === '::before' || pseudo === '::after' || pseudo === '::marker') {
        if (hasUnflaggedAnimDependent(ev?.target ?? null)) {
          state.invalidated = true;
          state.unsafeToRetry = true;
        }
        return;
      }
      const evType = String(ev?.type ?? '');
      if (evType.startsWith('transition')) {
        const prop = String(ev?.propertyName ?? '').toLowerCase();
        if (prop && !prop.startsWith('--') && !CSS_AFFECTING_PROPS.has(prop)) return;
      } else if (evType.startsWith('animation')) {
        const animName = String(ev?.animationName ?? '');
        if (!state.cssOpaque && animName && state.benignKeyframes.has(animName) && !state.unsafeKeyframes.has(animName)) return;
      }
      if (hasUnflaggedAnimDependent(ev?.target ?? null)) {
        state.invalidated = true;
        state.unsafeToRetry = true;
      }
    };
    const onSlotChange = () => { state.invalidated = true; state.unsafeToRetry = true; };
    state.isSecretEl = isSecretEl;
    state.sigOf = sigOf;
    state.onMutation = onMutation;
    state.labelTargetsOf = labelTargetsOf;
    state.registerLabelDep = registerLabelDep;
    state.addFlag = addFlag;
    const observe = (root) => {
      if (!root || observedRoots.has(root)) return;
      observedRoots.add(root);
      analyzeRootCss(root);
      if (typeof MutationObserver === 'function') {
        // Observe ALL attributes with attributeOldValue: false (so selector/style/attr() generated-label races are caught without ever copying secret attribute values) plus `id`/`for` oldValue (Round 7 P2-5, Round 16 P1-2).
        const moMain = new MutationObserver(onMutation);
        moMain.observe(root, { attributes: true, attributeOldValue: false, characterData: true, subtree: true, childList: true });
        observers.push(moMain);
        const moIds = new MutationObserver(onMutation);
        moIds.observe(root, { attributes: true, attributeFilter: idWatchAttrs, attributeOldValue: true, subtree: true });
        observers.push(moIds);
      }
      if (typeof root.addEventListener === 'function') {
        root.addEventListener('slotchange', onSlotChange, true);
        listeners.push({ target: root, type: 'slotchange', fn: onSlotChange });
        for (const evType of ANIM_EVENTS) {
          root.addEventListener(evType, onAnimEvent, { capture: true, passive: true });
          listeners.push({ target: root, type: evType, fn: onAnimEvent });
        }
      }
      if (root === document && typeof globalThis.addEventListener === 'function') {
        for (const evType of ANIM_EVENTS) {
          globalThis.addEventListener(evType, onAnimEvent, { capture: true, passive: true });
          listeners.push({ target: globalThis, type: evType, fn: onAnimEvent });
        }
      }
    };
    observeRoot = observe;
    state.observeRoot = observe;
    // Pass 1: observe all roots, collect marked wrappers + their full ancestor closure (`markedAncestors`), and collect non-marked fields.
    const OWNS_IDS_MAX = 1_024;
    const OWNS_CHARS_MAX = 16_384;
    let ownsIdChars = 0;
    let enqueuedNodes = 0;
    const rootStack = [[document, false]];
    while (rootStack.length && !state.overflow && !state.invalidated) {
      const [root, rootMarked] = rootStack.pop();
      if (!root) continue;
      observe(root);
      const elStack = [];
      for (let c = root.firstElementChild; c; c = c.nextElementSibling) {
        if (++enqueuedNodes > maxNodes || ((enqueuedNodes & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; break; }
        elStack.push([c, rootMarked]);
      }
      while (elStack.length && !state.overflow && !state.invalidated) {
        const [el, markedNow] = elStack.pop();
        if (!el || !step()) break;
        const ownMarked = isMarked(el);
        const nextMarked = markedNow || ownMarked;
        if (!nextMarked) {
          // Record bounded pre-snapshot AX ownership (`aria-owns` and reflected `ariaOwnsElements`), failing closed on oversized attributes or retained ID budget overflow (Round 19 P1-1, Round 30 P2-2, Round 43 P2-2).
          const ownsAttr = readAttr(el, 'aria-owns');
          if (ownsAttr.overflow) { state.overflow = true; break; }
          const ownsEls = el.ariaOwnsElements;
          if (ownsAttr.value || (ownsEls && ownsEls.length > 0)) {
            const targetsSet = new Set();
            if (ownsAttr.value) {
              const ids = ownsAttr.value.split(/\s+/).filter(Boolean);
              if (ids.length > 64) { state.overflow = true; break; }
              for (const id of ids) {
                if (!state.ownsIds.has(id)) {
                  ownsIdChars += id.length;
                  if (state.ownsIds.size >= OWNS_IDS_MAX || ownsIdChars > OWNS_CHARS_MAX) { state.overflow = true; break; }
                  state.ownsIds.add(id);
                }
                const owned = typeof root.getElementById === 'function' ? root.getElementById(id) : null;
                if (owned) targetsSet.add(owned);
              }
              if (state.overflow) break;
            }
            if (ownsEls && typeof ownsEls.length === 'number') {
              if (ownsEls.length > 64) { state.overflow = true; break; }
              for (let i = 0; i < ownsEls.length; i++) if (ownsEls[i]) targetsSet.add(ownsEls[i]);
            }
            if (state.ownsTargets.size >= OWNS_IDS_MAX) { state.overflow = true; break; }
            state.ownsTargets.set(el, targetsSet);
          }
          if (el.tagName === 'LABEL') {
            const forAttr = readAttr(el, 'for');
            if (forAttr.overflow) { state.overflow = true; break; }
            if (forAttr.value) {
              let rootFor = state.forLabels.get(root);
              if (!rootFor) { rootFor = new Map(); state.forLabels.set(root, rootFor); }
              let lblSet = rootFor.get(forAttr.value);
              if (!lblSet) { lblSet = new Set(); rootFor.set(forAttr.value, lblSet); }
              lblSet.add(el);
            }
          }
        }
        if (el.tagName === 'TITLE' && (nextMarked || hasMarkedAncestor(el))) state.rootTitleSecret = true;
        if (ownMarked) {
          if (el.tagName === 'HTML' || el.tagName === 'HEAD' || el.tagName === 'TITLE') state.rootTitleSecret = true;
          recordMarkedAncestors(el);
          addFlag(state.markedWrappers, el);
          addFlag(state.secret, el);
        } else if (!markedNow && isField(el)) {
          state.fields.add(el);
        } else if (!markedNow && (el.tagName?.includes('-') || el.hasAttribute?.('is'))) {
          // Track custom elements (e.g. ElementInternals textboxes) for pre-snapshot label & attribute observation (Round 12 P1-2).
          state.customCandidates.add(el);
        }
        if (el.shadowRoot) {
          state.hadOpenShadow.add(el);
          // Manual slot assignment lacks page-unstoppable continuous observation: conservatively redact the host and its composed subtree (Round 32 P1-1).
          if (el.shadowRoot.slotAssignment === 'manual') {
            recordMarkedAncestors(el);
            addFlag(state.secret, el);
          }
          rootStack.push([el.shadowRoot, nextMarked]);
        }
        for (let c = el.firstElementChild; c; c = c.nextElementSibling) {
          if (++enqueuedNodes > maxNodes || ((enqueuedNodes & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; break; }
          elStack.push([c, nextMarked]);
        }
      }
    }
    // Pass 2: classify uncovered fields once `markedAncestors` is complete; skip descendants covered via slot/shadow marked ancestry without reading their attributes (Round 5 P1-2, P1-3, Round 6 P2-3, Round 7 P1-3, P1-4).
    for (const el of state.fields) {
      if (state.overflow || state.invalidated) break;
      if (isMarked(el) || hasMarkedAncestor(el)) continue;
      state.observedControls.add(el);
      registerDepAncestors(el, el);
      const { targets, groupLabelEls, truncated } = labelTargetsOf(el);
      if (truncated) { addFlag(state.secret, el); continue; }
      for (const t of targets) registerLabelDep(t, el);
      for (const gEl of groupLabelEls) registerGroupDep(gEl, el);
      if (!state.secret.has(el) && isSecretEl(el, true)) addFlag(state.secret, el);
      if (!state.secret.has(el)) {
        const sig = sigOf(el, true);
        if (sig === 'tainted') addFlag(state.secret, el);
        else state.sigs.set(el, sig);
      }
    }
    // Register pre-snapshot label dependencies & signatures for custom elements so AX-only ElementInternals controls are continuously observed (Round 12 P1-2).
    for (const el of state.customCandidates) {
      if (state.overflow || state.invalidated) break;
      if (isMarked(el) || hasMarkedAncestor(el)) continue;
      state.observedControls.add(el);
      registerDepAncestors(el, el);
      const { targets, groupLabelEls, truncated } = labelTargetsOf(el);
      if (truncated) { addFlag(state.secret, el); continue; }
      for (const t of targets) registerLabelDep(t, el);
      for (const gEl of groupLabelEls) registerGroupDep(gEl, el);
      const sig = sigOf(el, true);
      if (sig === 'tainted') addFlag(state.secret, el);
      else state.sigs.set(el, sig);
    }
    // Check active Web Animations touching `content`, `--*`, or `::before`/`::after` on label deps/ancestors (Round 17 P1-1).
    if (!state.overflow && !state.invalidated) checkAnimations('arm');
    if (state.overflow || state.invalidated) {
      disconnectAll();
      return { armed: true, token, overflow: true };
    }
    if (typeof setTimeout === 'function') {
      state.timer = setTimeout(() => { cleanupState(state); guards.delete(token); }, ttlMs);
    }
    guards.set(token, state);
    return { armed: true, token, overflow: false };
  } catch {
    disconnectAll();
    return { armed: false, token, overflow: true };
  }
}

/**
 * Drains snapshot-window mutations and computes finalized `flagged`/`markedWrappers` Sets while KEEPING
 * observers armed (`state.checking = true`) through membership resolution and `withoutSecrets` DOM descriptions
 * so any light-DOM reparenting or attribute flip during those async steps invalidates the read on seal (P1-1).
 */
function finishTreeGuardInWorld(token, maxFlagged) {
  const KEY = '__impeccableTreeGuards';
  const guards = globalThis[KEY];
  const state = (guards instanceof Map) ? guards.get(token) : null;
  if (!state || state.token !== token) return { status: 'missing', token, checkAll: false, rootTitleSecret: true };
  const cleanupAll = () => {
    if (guards instanceof Map) guards.delete(token);
    if (state.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(state.timer); } catch {} }
    for (const mo of state.observers ?? []) { try { mo.disconnect(); } catch {} }
    for (const l of state.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
  };
  try {
    for (const mo of state.observers) state.onMutation(mo.takeRecords());
    if (state.overflow || state.invalidated) {
      const cleanRetry = Boolean(state.invalidated && !state.overflow && !state.unsafeToRetry && state.secret.size === 0 && state.markedWrappers.size === 0 && state.mutated.size === 0);
      if (!cleanRetry) cleanupAll();
      return { status: 'failed', token, checkAll: false, rootTitleSecret: true, invalidated: Boolean(state.invalidated), retryable: cleanRetry, keptArmed: cleanRetry };
    }
    const flagged = new Set();
    const markedWrappers = new Set();
    const markedAncestors = new Set();
    const addOut = (node) => {
      if (state.overflow || state.invalidated || !node) return false;
      if (node.isConnected === false) { state.invalidated = true; state.unsafeToRetry = true; return false; }
      flagged.add(node);
      if (node.nodeType === 1 && !state.isField(node)) state.hasNonFieldFlag = true;
      if (flagged.size > maxFlagged) { state.overflow = true; return false; }
      return true;
    };
    for (const n of state.markedWrappers) {
      if (n.isConnected === false) { state.invalidated = true; state.unsafeToRetry = true; break; }
      markedWrappers.add(n);
      state.recordMarkedAncestors(n, markedAncestors);
    }
    for (const n of state.secret) if (!addOut(n)) break;
    for (const n of state.mutated) if (!addOut(n)) break;
    const postFields = [];
    const ownerMap = new Map();
    const postOwnsTargets = new Map();
    const postForLabels = new Map();
    const scanDeadlineAt = Date.now() + 1_500;
    state.phaseDeadlineAt = scanDeadlineAt;
    state.cssMatchCount = 0;
    state.genContentCache = new Map();
    let enqueuedNodes = 0;
    const rootStack = [[document, false]];
    while (rootStack.length && !state.overflow && !state.invalidated) {
      const [root, rootMarked] = rootStack.pop();
      if (!root) continue;
      const elStack = [];
      for (let c = root.firstElementChild; c; c = c.nextElementSibling) {
        if (++enqueuedNodes > state.maxNodes || ((enqueuedNodes & 63) === 0 && Date.now() > scanDeadlineAt)) { state.overflow = true; break; }
        elStack.push([c, rootMarked]);
      }
      while (elStack.length && !state.overflow && !state.invalidated) {
        const [el, markedNow] = elStack.pop();
        if (!el || ++state.budget > state.maxNodes || ((state.budget & 63) === 0 && Date.now() > scanDeadlineAt)) { state.overflow = true; break; }
        const ownMarked = state.isMarked(el);
        const nextMarked = markedNow || ownMarked;
        if (!nextMarked) {
          if (el.tagName === 'LABEL') {
            const forRaw = el.getAttribute?.('for');
            if (forRaw != null) {
              const forStr = String(forRaw);
              if (forStr.length > 4_096) { state.overflow = true; break; }
              if (forStr) {
                let rootFor = postForLabels.get(root);
                if (!rootFor) { rootFor = new Map(); postForLabels.set(root, rootFor); }
                let lblSet = rootFor.get(forStr);
                if (!lblSet) { lblSet = new Set(); rootFor.set(forStr, lblSet); }
                lblSet.add(el);
              }
            }
          }
          const ownsRaw = el.getAttribute?.('aria-owns');
          const ownsStr = ownsRaw == null ? '' : String(ownsRaw);
          if (ownsStr.length > 4_096) { state.overflow = true; break; }
          const ownsEls = el.ariaOwnsElements;
          if (ownsStr || (ownsEls && ownsEls.length > 0)) {
            const curTargets = new Set();
            if (ownsStr && typeof root.getElementById === 'function') {
              const ids = ownsStr.split(/\s+/).filter(Boolean);
              if (ids.length > 64) { state.overflow = true; break; }
              for (const id of ids) {
                const owned = root.getElementById(id);
                if (owned) {
                  curTargets.add(owned);
                  let owSet = ownerMap.get(owned);
                  if (!owSet) { owSet = new Set(); ownerMap.set(owned, owSet); }
                  owSet.add(el);
                }
              }
            }
            if (ownsEls && typeof ownsEls.length === 'number') {
              if (ownsEls.length > 64) { state.overflow = true; break; }
              for (let i = 0; i < ownsEls.length; i++) {
                const owned = ownsEls[i];
                if (owned) {
                  curTargets.add(owned);
                  let owSet = ownerMap.get(owned);
                  if (!owSet) { owSet = new Set(); ownerMap.set(owned, owSet); }
                  owSet.add(el);
                }
              }
            }
            if (postOwnsTargets.size >= 1_024) { state.overflow = true; break; }
            postOwnsTargets.set(el, curTargets);
          }
        }
        if (el.tagName === 'TITLE' && (nextMarked || state.hasMarkedAncestor(el))) state.rootTitleSecret = true;
        if (ownMarked) {
          if (el.tagName === 'HTML' || el.tagName === 'HEAD' || el.tagName === 'TITLE') state.rootTitleSecret = true;
          markedWrappers.add(el);
          state.recordMarkedAncestors(el, markedAncestors, ownerMap);
          addOut(el);
        } else if (!markedNow && state.isField(el)) {
          postFields.push(el);
        }
        if (el.shadowRoot) {
          if (!state.hadOpenShadow.has(el)) {
            state.invalidated = true;
            state.unsafeToRetry = true;
            break;
          }
          if (el.shadowRoot.slotAssignment === 'manual') addOut(el);
          rootStack.push([el.shadowRoot, nextMarked]);
        }
        for (let c = el.firstElementChild; c; c = c.nextElementSibling) {
          if (++enqueuedNodes > state.maxNodes || ((enqueuedNodes & 63) === 0 && Date.now() > scanDeadlineAt)) { state.overflow = true; break; }
          elStack.push([c, nextMarked]);
        }
      }
    }
    // Verify pre-snapshot AX ownership (`aria-owns` and `ariaOwnsElements`) did not change during the snapshot window (Round 19 P1-1).
    if (!state.overflow && !state.invalidated && state.ownsTargets instanceof Map) {
      if (postOwnsTargets.size !== state.ownsTargets.size) {
        state.invalidated = true;
        state.unsafeToRetry = true;
      } else {
        for (const [ownerEl, prevSet] of state.ownsTargets) {
          const curSet = postOwnsTargets.get(ownerEl);
          if (!curSet || curSet.size !== prevSet.size) { state.invalidated = true; state.unsafeToRetry = true; break; }
          for (const t of prevSet) if (!curSet.has(t)) { state.invalidated = true; state.unsafeToRetry = true; break; }
          if (state.invalidated) break;
        }
      }
    }
    state.forLabels = postForLabels;
    state.markedAncestors = markedAncestors;
    // Never recompute signatures or read metadata for controls already flagged secret (Round 23 P2-4).
    for (const el of postFields) {
      if (state.overflow || state.invalidated) break;
      if (flagged.has(el) || state.hasMarkedAncestor(el)) continue;
      if (state.isSecretEl(el)) { addOut(el); continue; }
      if (state.sigs.has(el) && state.sigs.get(el) !== state.sigOf(el)) addOut(el);
    }
    for (const [el, prevSig] of state.sigs) {
      if (state.overflow || state.invalidated) break;
      if (!el.isConnected) { state.invalidated = true; state.unsafeToRetry = true; break; }
      if (flagged.has(el)) continue;
      if (state.isMarked(el) || state.hasMarkedAncestor(el)) { addOut(el); continue; }
      if (state.sigOf(el) !== prevSig) addOut(el);
    }
    // Flag dedicated external label/description targets of secret/flagged fields so their text-bearing subtrees are also redacted even when Blink omits AX `relatedNodes` (Round 31 P1-3).
    if (!state.overflow && !state.invalidated && flagged.size > 0) {
      const controlStrictAncestors = new Set();
      const recordControlAncs = (ctrl) => {
        let anc = ctrl?.assignedSlot ?? ctrl?.parentNode ?? ctrl?.host ?? null;
        let hops = 0;
        while (anc && ++hops <= 200) {
          if (anc.nodeType === 1) controlStrictAncestors.add(anc);
          anc = anc.assignedSlot ?? anc.parentNode ?? anc.host ?? null;
        }
      };
      for (const c of state.observedControls ?? []) recordControlAncs(c);
      for (const c of postFields) recordControlAncs(c);
      const isFlaggedOnlyTarget = (target) => {
        if (!target || target.nodeType !== 1 || target.isConnected === false) return false;
        const tag = target.tagName;
        if (tag === 'FIELDSET' || tag === 'FORM' || tag === 'BODY' || tag === 'HTML') return false;
        if (controlStrictAncestors.has(target) || flagged.has(target)) return false;
        const deps = state.labelDeps?.get(target);
        if (deps) {
          for (const depField of deps) if (!flagged.has(depField)) return false;
        }
        return true;
      };
      const extLabelCandidates = new Set();
      const enclosingSources = new Set();
      for (const el of Array.from(flagged)) {
        if (state.overflow || state.invalidated) break;
        if (!el || el.nodeType !== 1 || !state.isField(el)) continue;
        if (el.labels) {
          for (let i = 0; i < el.labels.length; i++) if (el.labels[i]) extLabelCandidates.add(el.labels[i]);
        }
        // Carry forward enclosing `<label>` ancestors for custom controls (e.g. contenteditable / role="textbox" inside `<label><div role="group">...</div></label>`) even when Blink emits no native `.labels` or AX `relatedNodes` (Round 36 P1-1, Round 43 P1-1).
        let ancLbl = el.assignedSlot ?? el.parentNode ?? el.host ?? null;
        let lblHops = 0;
        while (ancLbl && ++lblHops <= 100) {
          if (ancLbl.nodeType === 1 && ancLbl.tagName === 'LABEL') extLabelCandidates.add(ancLbl);
          ancLbl = ancLbl.assignedSlot ?? ancLbl.parentNode ?? ancLbl.host ?? null;
        }
        const rn = el.getRootNode?.() ?? document;
        const idRaw = el.getAttribute?.('id');
        if (idRaw != null && String(idRaw).length <= 4_096 && String(idRaw)) {
          const matching = postForLabels.get(rn)?.get(String(idRaw));
          if (matching) for (const lbl of matching) extLabelCandidates.add(lbl);
        }
        for (const attr of ['aria-labelledby', 'aria-describedby']) {
          const raw = el.getAttribute?.(attr);
          if (raw == null) continue;
          const str = String(raw);
          if (str.length > 4_096) continue;
          const ids = str.split(/\s+/).filter(Boolean);
          if (ids.length > 64) continue;
          if (typeof rn.getElementById === 'function') {
            for (const id of ids) {
              const refEl = rn.getElementById(id);
              if (refEl) extLabelCandidates.add(refEl);
            }
          }
        }
        for (const prop of ['ariaLabelledByElements', 'ariaDescribedByElements']) {
          const list = el?.[prop];
          if (list && typeof list.length === 'number' && list.length <= 64) {
            for (let i = 0; i < list.length; i++) if (list[i]) extLabelCandidates.add(list[i]);
          }
        }
      }
      for (const target of extLabelCandidates) {
        if (state.overflow || state.invalidated) break;
        if (isFlaggedOnlyTarget(target)) {
          if (!addOut(target)) break;
        } else if (
          target
          && target.nodeType === 1
          && target.isConnected !== false
          && !flagged.has(target)
          && target.tagName !== 'FIELDSET'
          && target.tagName !== 'FORM'
          && target.tagName !== 'BODY'
          && target.tagName !== 'HTML'
          && controlStrictAncestors.has(target)
        ) {
          enclosingSources.add(target);
          if (enclosingSources.size > maxFlagged) { state.overflow = true; break; }
        }
      }
      state.enclosingSources = enclosingSources;
    }
    if (state.overflow || state.invalidated || flagged.size > maxFlagged) {
      const cleanRetry = Boolean(state.invalidated && !state.overflow && !state.unsafeToRetry && flagged.size === 0 && state.secret.size === 0 && state.markedWrappers.size === 0 && state.mutated.size === 0);
      if (!cleanRetry) cleanupAll();
      return { status: 'failed', token, checkAll: false, rootTitleSecret: true, invalidated: Boolean(state.invalidated), retryable: cleanRetry, keptArmed: cleanRetry };
    }
    const flaggedAncestors = new Set(markedAncestors);
    for (const n of flagged) {
      if (state.overflow || state.invalidated) break;
      state.recordMarkedAncestors(n, flaggedAncestors, ownerMap);
    }
    if (state.overflow || state.invalidated) {
      const cleanRetry = Boolean(state.invalidated && !state.overflow && !state.unsafeToRetry && state.secret.size === 0 && state.markedWrappers.size === 0 && state.mutated.size === 0);
      if (!cleanRetry) cleanupAll();
      return { status: 'failed', token, checkAll: false, rootTitleSecret: true, invalidated: Boolean(state.invalidated), retryable: cleanRetry, keptArmed: cleanRetry };
    }
    state.flagged = flagged;
    state.markedWrappers = markedWrappers;
    state.forLabels = postForLabels;
    state.markedAncestors = markedAncestors;
    state.flaggedAncestors = flaggedAncestors;
    // Keep observers armed (`checking = true`) through membership resolution & DOM descriptions until `sealTreeGuardInWorld` (P1-1).
    state.checking = true;
    const checkAll = markedWrappers.size > 0 || state.hasNonFieldFlag;
    return {
      status: (!flagged.size && !markedWrappers.size) ? 'empty' : 'check',
      token,
      checkAll,
      rootTitleSecret: state.rootTitleSecret,
    };
  } catch {
    cleanupAll();
    return { status: 'failed', token, checkAll: false, rootTitleSecret: true };
  }
}

/**
 * Continuously re-arms an already-live tree guard for a retry attempt WITHOUT disconnecting observers
 * or discarding accumulated taint (Round 14 P1-1). Any sensitive mutation that arrived during turnaround
 * immediately fails closed and disconnects.
 */
function rearmTreeGuardInWorld(token) {
  const KEY = '__impeccableTreeGuards';
  const guards = globalThis[KEY];
  const state = (guards instanceof Map) ? guards.get(token) : null;
  if (!state || state.token !== token) return { armed: false, token, retryable: false };
  const cleanupAll = () => {
    if (guards instanceof Map) guards.delete(token);
    if (state.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(state.timer); } catch {} }
    for (const mo of state.observers ?? []) { try { mo.disconnect(); } catch {} }
    for (const l of state.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
  };
  try {
    for (const mo of state.observers ?? []) state.onMutation(mo.takeRecords());
    if (state.overflow || state.unsafeToRetry || state.secret.size > 0 || state.markedWrappers.size > 0 || state.mutated.size > 0) {
      cleanupAll();
      return { armed: false, token, retryable: false };
    }
    state.invalidated = false;
    state.checking = false;
    state.flagged = null;
    state.enclosingSources = null;
    state.budget = 0;
    const rearmDeadlineAt = Date.now() + 1_500;
    state.phaseDeadlineAt = rearmDeadlineAt;
    state.cssMatchCount = 0;
    state.genContentCache = new Map();
    let rearmEnqueued = 0;
    const rootStack = [[document, false]];
    while (rootStack.length && !state.overflow && !state.invalidated) {
      const [root, rootMarked] = rootStack.pop();
      if (!root) continue;
      const elStack = [];
      for (let c = root.firstElementChild; c; c = c.nextElementSibling) {
        if (++rearmEnqueued > state.maxNodes || ((rearmEnqueued & 63) === 0 && Date.now() > rearmDeadlineAt)) { state.overflow = true; break; }
        elStack.push([c, rootMarked]);
      }
      while (elStack.length && !state.overflow && !state.invalidated) {
        const [el, markedNow] = elStack.pop();
        if (!el || ++state.budget > state.maxNodes || ((state.budget & 63) === 0 && Date.now() > rearmDeadlineAt)) { state.overflow = true; break; }
        const ownMarked = state.isMarked(el);
        if (ownMarked || state.hasMarkedAncestor(el)) { state.unsafeToRetry = true; state.invalidated = true; break; }
        if (el.shadowRoot) {
          if (!state.hadOpenShadow.has(el)) { state.unsafeToRetry = true; state.invalidated = true; break; }
          rootStack.push([el.shadowRoot, markedNow]);
        }
        if (state.isField(el) || el.tagName?.includes('-') || el.hasAttribute?.('is')) {
          if (!state.observedControls.has(el)) {
            // A brand-new control/custom element appeared during the benign retry window: treat as unsafe to retry without fresh history.
            state.unsafeToRetry = true;
            state.invalidated = true;
            break;
          }
        }
        for (let c = el.firstElementChild; c; c = c.nextElementSibling) {
          if (++rearmEnqueued > state.maxNodes || ((rearmEnqueued & 63) === 0 && Date.now() > rearmDeadlineAt)) { state.overflow = true; break; }
          elStack.push([c, markedNow]);
        }
      }
    }
    if (state.overflow || state.invalidated || state.unsafeToRetry) {
      cleanupAll();
      return { armed: false, token, retryable: false };
    }
    return { armed: true, token };
  } catch {
    cleanupAll();
    return { armed: false, token, retryable: false };
  }
}

/**
 * Final validation run AFTER all frame reads, membership resolution, and `withoutSecrets` complete (P1-1, Round 16 P1-1).
 * Always drains pending mutations, revalidates unflagged control signatures, and disconnects synchronously so no
 * post-seal invalidation is ever silently discarded.
 */
function sealTreeGuardInWorld(token) {
  const KEY = '__impeccableTreeGuards';
  const guards = globalThis[KEY];
  const state = (guards instanceof Map) ? guards.get(token) : null;
  if (!state || state.token !== token) return { ok: false, token };
  const cleanupAll = () => {
    if (guards instanceof Map) guards.delete(token);
    if (state.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(state.timer); } catch {} }
    for (const mo of state.observers ?? []) { try { mo.disconnect(); } catch {} }
    for (const l of state.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
  };
  try {
    state.phaseDeadlineAt = Date.now() + 1_500;
    state.cssMatchCount = 0;
    state.genContentCache = new Map();
    for (const mo of state.observers ?? []) {
      const recs = mo.takeRecords();
      if (recs.length) state.onMutation(recs);
    }
    // Revalidate stored signatures and active content-affecting animations before final sealing (Round 15 P1-3, Round 17 P1-1).
    if (!state.overflow && !state.invalidated && typeof state.checkAnimations === 'function') {
      state.checkAnimations('seal');
    }
    if (!state.overflow && !state.invalidated && state.sigs instanceof Map && typeof state.sigOf === 'function') {
      for (const [el, prevSig] of state.sigs) {
        if (state.flagged?.has(el)) continue;
        if (!el?.isConnected) {
          state.invalidated = true;
          state.unsafeToRetry = true;
          break;
        }
        const curSig = state.sigOf(el);
        if (state.overflow) break;
        if (curSig !== prevSig) {
          state.invalidated = true;
          state.unsafeToRetry = true;
          break;
        }
      }
    }
    const ok = !state.overflow && !state.invalidated;
    const cleanRetry = Boolean(state.invalidated && !state.overflow && !state.unsafeToRetry && state.secret.size === 0 && state.markedWrappers.size === 0 && state.mutated.size === 0 && !(state.flagged?.size));
    cleanupAll();
    return { ok, token, invalidated: Boolean(state.invalidated), retryable: cleanRetry, keptArmed: false };
  } catch {
    cleanupAll();
    return { ok: false, token };
  }
}

/**
 * Batched in-world membership predicate invoked via `Runtime.callFunctionOn` with `this` + `arguments[1..N]` as
 * resolved DOM nodes, returning an integer code per node (`2` direct flagged, `1` containsFlagged ancestor, `0` clean)
 * without ever rereading secret AX payloads or DOM attributes across CDP (Round 17 P2-4, Round 16 P2-5).
 */
function classifyFlaggedBatchInWorld(token) {
  const guards = globalThis.__impeccableTreeGuards;
  const st = (guards instanceof Map) ? guards.get(token) : null;
  if (!st || st.token !== token) return null;
  const set = st.flagged instanceof Set ? st.flagged : st.secret;
  if (!(set instanceof Set)) return null;
  const out = [];
  for (let i = 0; i < arguments.length; i++) {
    const node = i === 0 ? this : arguments[i];
    const containsFlagged = Boolean(node && (st.flaggedAncestors?.has(node) || st.markedAncestors?.has(node)));
    let cur = node;
    let hops = 0;
    let direct = false;
    while (cur && ++hops <= 200) {
      if (set.has(cur) || st.markedWrappers?.has(cur)) { direct = true; break; }
      if (cur.assignedSlot) { cur = cur.assignedSlot; continue; }
      if (cur.parentNode) { cur = cur.parentNode; continue; }
      if (cur.host) { cur = cur.host; continue; }
      break;
    }
    if (hops > 200) return null;
    const isEnclosingSource = Boolean(!direct && node && st.enclosingSources?.has(node));
    out.push(direct ? 2 : isEnclosingSource ? 3 : containsFlagged ? 1 : 0);
  }
  return out;
}

/**
 * In-world node classifier invoked via `Runtime.callFunctionOn` on resolved AX nodes (`this`), returning
 * `{ secret, marked }` booleans without copying arbitrary DOM attributes across CDP (Round 9 P2-4).
 */
function classifyNodeInWorld(token, label, textLike, description, checkGroup = false) {
  const guards = globalThis.__impeccableTreeGuards;
  const st = (guards instanceof Map) ? guards.get(token) : null;
  if (!st || st.token !== token || !this || this.nodeType !== 1) return null;
  st.phaseDeadlineAt = Date.now() + 1_500;
  st.cssMatchCount = 0;
  st.genContentCache = new Map();
  const marked = Boolean(st.isMarked?.(this) || st.hasMarkedAncestor?.(this));
  if (marked) return { secret: true, marked: true };
  if (checkGroup) {
    // Reject `:defined` custom group providers whose accessible group name can come from unobservable `ElementInternals` (Round 24 P1-2).
    const okGroup = typeof st.hasObservableCustomGroupName === 'function' ? st.hasObservableCustomGroupName(this) : true;
    return { secret: !okGroup, marked: false };
  }
  const input = this.tagName === 'INPUT';
  const namedField = input ? Boolean(st.isTextLike?.(this)) : Boolean(textLike);
  if (namedField) {
    // Require observable native/ARIA DOM control semantics and pre-snapshot coverage; conservatively redact controls relying on unobservable ElementInternals (Round 13 P1-4, Round 14 P2-3, Round 24 P2-4).
    const domField = Boolean(st.isField?.(this));
    const observed = Boolean(st.observedControls?.has(this) || domField);
    if (!domField || !observed || st.flaggedAncestors?.has(this) || st.markedAncestors?.has(this)) return { secret: true, marked: false };
    const isCustom = Boolean(this.tagName?.includes('-') || this.hasAttribute?.('is'));
    if (isCustom) {
      const okCustom = typeof st.hasObservableCustomSemantics === 'function'
        ? st.hasObservableCustomSemantics(this)
        : (typeof this.matches === 'function' ? (() => { try { return !this.matches(':defined'); } catch { return false; } })() : false);
      if (!okCustom) return { secret: true, marked: false };
      const hasDomName = Boolean(
        this.hasAttribute?.('aria-label')
        || this.hasAttribute?.('aria-labelledby')
        || this.hasAttribute?.('placeholder')
        || this.hasAttribute?.('title')
        || (this.labels?.length > 0)
        || (this.ariaLabelledByElements?.length > 0),
      );
      const hasDomDesc = Boolean(
        this.hasAttribute?.('aria-description')
        || this.hasAttribute?.('aria-describedby')
        || this.hasAttribute?.('title')
        || (this.ariaDescribedByElements?.length > 0),
      );
      const hasAxName = Boolean(label);
      const hasAxDesc = Boolean(description);
      if ((hasAxName && !hasDomName) || (hasAxDesc && !hasDomDesc)) return { secret: true, marked: false };
    }
  }
  if (st.isSecretEl?.(this, false, namedField)) return { secret: true, marked: false };
  const labelStr = typeof label === 'string' ? label : '';
  const descStr = typeof description === 'string' ? description : '';
  if (namedField && labelStr && (st.isPrimaryTextSecret ? st.isPrimaryTextSecret(labelStr) : st.matchesBoundedText?.(labelStr))) return { secret: true, marked: false };
  if (namedField && descStr) {
    const ordinary = Boolean(labelStr && st.isOrdinaryText?.(labelStr));
    if (st.matchesBoundedText?.(descStr, ordinary ? st.strongDescRe : undefined)) return { secret: true, marked: false };
  }
  let hidden = false;
  if (this.tagName === 'IFRAME' || this.tagName === 'FRAME') {
    if (typeof this.checkVisibility === 'function') {
      try {
        if (this.checkVisibility({ contentVisibilityAuto: false, opacityProperty: false, visibilityProperty: true }) === false) hidden = true;
      } catch {
        hidden = true;
      }
    }
    if (!hidden) {
      let prev = null;
      let cur = this;
      let hops = 0;
      while (cur && ++hops <= 64) {
        if (cur.nodeType === 1) {
          if (cur.hasAttribute?.('hidden') || cur.hasAttribute?.('inert')) { hidden = true; break; }
          if (String(cur.getAttribute?.('aria-hidden') ?? '').toLowerCase() === 'true') { hidden = true; break; }
          if (cur.tagName === 'DETAILS' && !cur.hasAttribute?.('open') && prev?.tagName !== 'SUMMARY') { hidden = true; break; }
          try {
            const stStyle = typeof globalThis.getComputedStyle === 'function' ? globalThis.getComputedStyle(cur) : cur.style;
            const disp = String(stStyle?.display ?? '').toLowerCase();
            const vis = String(stStyle?.visibility ?? '').toLowerCase();
            const cvis = String(stStyle?.contentVisibility ?? stStyle?.getPropertyValue?.('content-visibility') ?? '').toLowerCase();
            if (disp === 'none' || vis === 'hidden' || vis === 'collapse' || cvis === 'hidden') { hidden = true; break; }
          } catch {
            hidden = true;
            break;
          }
        }
        prev = cur;
        cur = cur.assignedSlot ?? cur.parentNode ?? cur.host ?? null;
      }
      if (cur && hops > 64) hidden = true;
    }
  }
  return { secret: false, marked: false, hidden };
}

/** Registers verified-clean external `<link>` owner elements inside the isolated world, bound 1-to-1 to a single guard token (Round 41 P1-3). */
function registerCleanSheetOwnersInWorld(token) {
  const KEY = '__impeccableCleanSheetOwners';
  const map = (globalThis[KEY] instanceof Map) ? globalThis[KEY] : (globalThis[KEY] = new Map());
  while (map.size >= 16) {
    const oldest = map.keys().next().value;
    if (oldest === undefined) break;
    map.delete(oldest);
  }
  const set = new Set();
  for (let i = 0; i < arguments.length; i++) {
    const node = i === 0 ? this : arguments[i];
    if (node && node.nodeType === 1 && node.tagName === 'LINK' && node.isConnected !== false) set.add(node);
  }
  map.set(token, set);
  return set.size;
}

/** Idempotent cleanup invoked from `finally` to release guard state, timers and observers (P2-7, P2-9). */
function cancelTreeGuardInWorld(token) {
  const owners = globalThis.__impeccableCleanSheetOwners;
  if (owners instanceof Map) owners.delete(token);
  const guards = globalThis.__impeccableTreeGuards;
  if (!(guards instanceof Map)) return;
  const state = guards.get(token);
  guards.delete(token);
  if (!state) return;
  if (state.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(state.timer); } catch {} }
  for (const mo of state.observers ?? []) { try { mo.disconnect(); } catch {} }
  for (const l of state.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
}

/**
 * Paired pre-snapshot closed-shadow-root guard run via `chrome.scripting.executeScript` (which has
 * `chrome.dom.openOrClosedShadowRoot`). Uses the exact same origin policy as `hearTree` (`about:blank`,
 * `about:srcdoc`, or `location.origin === homeOrigin`, P2-4), fails closed if `chrome.dom.openOrClosedShadowRoot`
 * is absent (P2-6), applies full observation to closed roots AND open shadow roots nested beneath them (P1-1),
 * and arms an automatic expiry timer (P2-7).
 */
function armClosedRootGuard(token, homeOrigin, namePattern, maxNodes, maxEntries, ttlMs, strongDescPattern = '') {
  const KEY = '__impeccableClosedGuards';
  const observers = [];
  const listeners = [];
  const cleanupState = (st) => {
    if (st?.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(st.timer); } catch {} }
    for (const entry of st?.observers ?? []) { try { entry.mo.disconnect(); } catch {} }
    for (const l of st?.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
  };
  const disconnectAll = () => cleanupState({ observers, listeners });
  try {
    delete globalThis.__impeccableFrameBind;
    const getClosed = globalThis.chrome?.dom?.openOrClosedShadowRoot;
    if (typeof getClosed !== 'function') return { ok: false, token, docToken: null, excluded: false, closedTainted: true, hasClosedRoots: false };
    const guards = (globalThis[KEY] instanceof Map) ? globalThis[KEY] : (globalThis[KEY] = new Map());
    const now = Date.now();
    for (const [k, prev] of guards) {
      if (!prev || (now - (prev.armedAt ?? 0)) > ttlMs) {
        cleanupState(prev);
        guards.delete(k);
      }
    }
    while (guards.size >= maxEntries) {
      const oldest = guards.keys().next().value;
      if (oldest === undefined) break;
      cleanupState(guards.get(oldest));
      guards.delete(oldest);
    }
    const docToken = `${token}:${Math.random().toString(36).slice(2, 10)}`;
    const href = String(globalThis.location?.href ?? '');
    const origin = String(globalThis.location?.origin ?? '');
    // Match `hearTree`'s `ours(url)` policy so inherited-origin `about:blank`/`about:srcdoc` frames stay correlated (P2-4).
    const sameOrigin = !href || href === 'about:blank' || href === 'about:srcdoc' || (homeOrigin !== null && origin === homeOrigin);
    if (!sameOrigin) {
      const exState = { token, docToken, armedAt: now, timer: null, excluded: true, observers: [], listeners: [] };
      if (typeof setTimeout === 'function') exState.timer = setTimeout(() => { guards.delete(token); }, ttlMs);
      guards.set(token, exState);
      return { ok: true, token, docToken, excluded: true, closedTainted: false, hasClosedRoots: false };
    }
    const html = 'http://www.w3.org/1999/xhtml';
    const re = typeof namePattern === 'string' && namePattern ? new RegExp(namePattern, 'iu') : null;
    const isOrdinaryNorm = (normText) => {
      const raw = String(normText ?? '').trim();
      if (!raw || raw.length > 160) return false;
      const tokens = raw.toLowerCase().split(/\s+/);
      if (tokens.length === 0 || tokens.length > 16) return false;
      const quals = new Set(['billing', 'shipping', 'mailing', 'home', 'work', 'delivery', 'residential', 'business', 'contact', 'recipient', 'optional', 'required', 'or', 'and']);
      const oneWord = new Set(['postal', 'postcode', 'zip', 'zipcode', 'city', 'town', 'state', 'province', 'region', 'country', 'county', 'street', 'address', 'apt', 'apartment', 'suite', 'unit', 'email', 'phone', 'company', 'postleitzahl', 'rechnungsadresse', 'lieferadresse', 'strasse', 'stadt', 'land', 'ciudad', 'pais', 'ville', 'pays', 'indirizzo', 'citta', 'cep', 'endereco', '郵便番号', '住所', '請求先住所', '市区町村', 'メール', 'メールアドレス', '電話番号', '検索', 'クーポンコード', '邮政编码', '郵政編碼', '邮编', '郵編', '地址', '账单地址', '賬單地址', '城市', '搜索', '우편번호', '주소', '검색', 'адрес', 'город', 'поиск']);
      const twoWord = new Set(['postal code', 'post code', 'zip code', 'street address', 'address line', 'promo code', 'coupon code', 'discount code', 'voucher code', 'referral code', 'e mail', 'email address', 'phone number', 'company name', 'card title', 'map pin', 'pin note', 'postcard number', 'codigo postal', 'code postal', 'codice postale', '청구 주소', 'почтовый индекс']);
      const threeWord = new Set(['e mail address', 'pin to top', 'direccion de facturacion', 'direccion de envio', 'adresse de facturation', 'adresse de livraison']);
      const hintPrefixes1 = new Set(['max', 'maximum', 'min', 'minimum', 'exact', 'exactly', 'only']);
      const hintAdjs = new Set(['alphanumeric', 'numeric', 'alphabetic', 'alpha', 'uppercase', 'lowercase']);
      const hintUnits = new Set(['digit', 'digits', 'char', 'chars', 'character', 'characters', 'letter', 'letters', 'number', 'numbers', 'ziffer', 'ziffern', 'zeichen', 'chiffre', 'chiffres', 'caractere', 'caracteres', 'digito', 'digitos', 'cifra', 'cifre']);
      const isSmallCount = (tok) => /^[1-9]\d?$/.test(tok);
      let hasCore = false;
      let hasHint = false;
      let i = 0;
      while (i < tokens.length) {
        if (i + 2 < tokens.length && threeWord.has(`${tokens[i]} ${tokens[i + 1]} ${tokens[i + 2]}`)) { hasCore = true; i += 3; continue; }
        if (i + 2 < tokens.length && tokens[i] === 'address' && tokens[i + 1] === 'line' && /^\d+$/.test(tokens[i + 2])) { hasCore = true; i += 3; continue; }
        if (i + 1 < tokens.length) {
          const pair = `${tokens[i]} ${tokens[i + 1]}`;
          if (twoWord.has(pair)) { hasCore = true; i += 2; continue; }
        }
        if (oneWord.has(tokens[i])) { hasCore = true; i += 1; continue; }
        if (quals.has(tokens[i])) { i += 1; continue; }
        if (!hasHint) {
          let j = i;
          if (j + 1 < tokens.length && ((tokens[j] === 'up' && tokens[j + 1] === 'to') || (tokens[j] === 'at' && (tokens[j + 1] === 'least' || tokens[j + 1] === 'most')))) j += 2;
          else if (hintPrefixes1.has(tokens[j])) j += 1;
          if (j < tokens.length && isSmallCount(tokens[j])) {
            j += 1;
            if (j + 1 < tokens.length && (tokens[j] === 'to' || tokens[j] === 'or') && isSmallCount(tokens[j + 1])) j += 2;
            else if (j < tokens.length && isSmallCount(tokens[j])) j += 1;
            if (j < tokens.length && hintAdjs.has(tokens[j])) j += 1;
            if (j < tokens.length && hintUnits.has(tokens[j])) { hasHint = true; i = j + 1; continue; }
          }
        }
        return false;
      }
      return hasCore;
    };
    const strongDescRe = typeof strongDescPattern === 'string' && strongDescPattern
      ? new RegExp(strongDescPattern, 'iu')
      : (re ? new RegExp(
        namePattern
          .replace(/\|\\b\(\?:credit\|debit\|payment\)\\s\+card\\b[\s\S]*$/, '')
          .replace('|\\b(?:valid|good)\\s+(?:thru|through)\\b|\\bexp(?:ir(?:es|y|ation))?\\s*(?:date|month|year|mm|yy|yyyy)\\b|^exp(?:ir(?:es|y|ation))?(?:\\s+(?:optional|required|date|month|year|mm|yy|yyyy|on))*$|^mm\\s*yy(?:yy)?$', '')
          .replace('\\s*digit\\s*(?:code|pin|otp|token)\\b', '\\s*digit\\s*(?:pin|otp|token)\\b'),
        'iu',
      ) : null);
    const norm = (s) => String(s ?? '').normalize('NFKC').replace(/[\u00C0-\u024F\u1E00-\u1EFF]/g, (c) => c.normalize('NFD').replace(/[\u0300-\u036f]/g, '')).replace(/(?<![\p{L}\p{N}])(?:[a-zA-Z0-9]\.){2,}[a-zA-Z0-9]?\.?(?![\p{L}\p{N}])/gu, (m) => m.replace(/\./g, '')).replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2').replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/([a-zA-Z])(\d)/g, '$1 $2').replace(/(\d)([a-zA-Z])/g, '$1 $2').replace(/#/g, ' # ').replace(/[^\p{L}\p{N}#]+/gu, ' ').trim();
    const nonText = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|time)$/;
    const fieldRoles = new Set(['textbox', 'searchbox', 'combobox', 'checkbox', 'radio', 'switch', 'slider', 'spinbutton', 'listbox']);
    const textRoles = new Set(['textbox', 'searchbox', 'combobox', 'spinbutton', 'listbox']);
    const labelWatchAttrs = ['id', 'for', 'slot', 'part', 'exportparts', 'title', 'aria-label', 'aria-description', 'aria-labelledby', 'aria-describedby', 'aria-owns', 'alt', 'data-impeccable-secret-field', 'data-impeccable-secret-maybe'];
    const closedWatchAttrs = ['type', 'autocomplete', 'name', 'placeholder', 'contenteditable', 'role', ...labelWatchAttrs];
    const LABEL_TEXT_MAX = 4_096;
    const ATTR_MAX = 4_096;
    // Bounded, fail-closed attribute reader: never silently truncates attributes used for classification (Round 9 P1-1).
    const readAttr = (el, k) => {
      const raw = el.getAttribute?.(k);
      if (raw == null) return { overflow: false, value: '' };
      const str = String(raw);
      if (str.length > ATTR_MAX) return { overflow: true, value: '' };
      return { overflow: false, value: str };
    };
    const matchesBoundedText = (str, matcher = re) => {
      if (!str || !matcher) return false;
      if (str.length > ATTR_MAX) return true;
      return matcher.test(norm(str));
    };
    const passiveCardPhraseRe = /\b(?:(?:as\s+)?(?:(?:shown|listed|printed|registered|used|linked|associated)\s+)?(?:on|for|of|from|with|to)\s+|matching\s+)(?:(?:the|your|this|a)\s+)?(?:(?:credit|debit|payment)\s+)?card\b|\b(?:(?:the|your|this|a)\s+)?(?:(?:credit|debit|payment)\s+card|kreditkarte|tarjeta\s+de\s+(?:credito|debito|pago)|carte\s+(?:bancaire|de\s+credit|de\s+debit)|carta\s+di\s+(?:credito|debito)|cartao\s+de\s+(?:credito|debito))\b|クレジットカード|デビットカード|プリペイドカード|银行卡|銀行卡|信用卡|借记卡|借記卡|신용카드|체크카드|банковск[\p{L}]*\s+карт[\p{L}]*|кредитн[\p{L}]*\s+карт[\p{L}]*|بطاقة\s+(?:الائتمان|الدفع)/giu;
    const isPassiveCardOrdinaryNorm = (nv) => {
      const raw = String(nv ?? '').trim();
      if (!raw || raw.length > 200) return false;
      const stripped = raw.replace(passiveCardPhraseRe, ' ').replace(/\s+/g, ' ').trim();
      if (!stripped || stripped === raw || (strongDescRe && strongDescRe.test(stripped))) return false;
      return isOrdinaryNorm(stripped, false);
    };
    const isPrimaryNormSecret = (nv) => Boolean(nv && re && re.test(nv) && !isPassiveCardOrdinaryNorm(nv));
    const isPrimaryTextSecret = (str) => {
      if (!str || !re) return false;
      if (str.length > ATTR_MAX) return true;
      return isPrimaryNormSecret(norm(str));
    };
    const getShort = (el, k) => String(el.getAttribute?.(k) ?? '').slice(0, 64).toLowerCase();
    const roleTokens = (el) => {
      const a = readAttr(el, 'role');
      if (a.overflow) return null;
      return a.value ? a.value.toLowerCase().split(/\s+/).filter(Boolean) : [];
    };
    const isMarked = (el) => el?.nodeType === 1 && (el.hasAttribute('data-impeccable-secret-field') || el.hasAttribute('data-impeccable-secret-maybe'));
    const isEditable = (el) => el?.nodeType === 1 && el.hasAttribute('contenteditable') && getShort(el, 'contenteditable') !== 'false';
    const isField = (el) => {
      if (el?.nodeType !== 1) return false;
      const tag = el.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
      if (isEditable(el)) return true;
      const roles = roleTokens(el);
      return roles === null || roles.some((r) => fieldRoles.has(r));
    };
    const isTextLike = (el) => {
      const tag = el.tagName;
      if (tag === 'INPUT') return !nonText.test(getShort(el, 'type'));
      if (tag === 'TEXTAREA' || tag === 'SELECT' || isEditable(el)) return true;
      const roles = roleTokens(el);
      return roles === null || roles.some((r) => textRoles.has(r));
    };
    const isCustomEl = (node) => Boolean(node?.nodeType === 1 && (node.tagName?.includes('-') || node.hasAttribute?.('is')));
    const isDefinedCustomEl = (node) => {
      if (!isCustomEl(node)) return false;
      if (typeof node.matches !== 'function') return true;
      try { return Boolean(node.matches(':defined')); } catch { return true; }
    };
    // Bounded, control-excluding observable-text check for custom ARIA overrides in closed-root guard (Round 25 P1-2, Round 27 P2-2).
    const hasObservableNodeText = (node, subjectNode = null) => {
      if (!node || node.nodeType !== 1) return false;
      if (isMarked(node) || hasMarkedAncestor(node)) return false;
      const rootLbl = readAttr(node, 'aria-label');
      if (rootLbl.overflow) return false;
      if (isDefinedCustomEl(node) && !rootLbl.value.trim()) return false;
      if (rootLbl.value.trim()) return true;
      if (node.tagName === 'IMG') {
        const rootAlt = readAttr(node, 'alt');
        if (rootAlt.overflow) return false;
        if (rootAlt.value.trim()) return true;
      }
      const stack = [node];
      const visited = new Set();
      let enqueued = 1;
      let totalChars = 0;
      const pushObs = (child) => {
        if (++enqueued > 128) return false;
        stack.push(child);
        return true;
      };
      while (stack.length) {
        const cur = stack.pop();
        if (!cur || visited.has(cur)) continue;
        visited.add(cur);
        if (cur.nodeType === 3) {
          const len = typeof cur.length === 'number' ? cur.length : String(cur.nodeValue ?? '').length;
          if (len > LABEL_TEXT_MAX || totalChars + len > LABEL_TEXT_MAX) return false;
          if (len > 0) {
            totalChars += len;
            const piece = typeof cur.substringData === 'function' ? cur.substringData(0, len) : String(cur.nodeValue ?? '');
            if (piece.trim()) return true;
          }
        } else if (cur.nodeType === 1) {
          if (isMarked(cur)) return false;
          if (cur === subjectNode) continue;
          if (isHiddenInput(cur)) continue;
          if (isValueBearingControl(cur)) return false;
          const curLbl = readAttr(cur, 'aria-label');
          if (curLbl.overflow) return false;
          if (cur !== node && isDefinedCustomEl(cur) && !curLbl.value.trim()) return false;
          if (curLbl.value.trim()) return true;
          if (cur.tagName === 'IMG') {
            const curAlt = readAttr(cur, 'alt');
            if (curAlt.overflow) return false;
            if (curAlt.value.trim()) return true;
          }
          if (cur.tagName === 'SLOT' && cur.getRootNode?.()?.slotAssignment === 'manual') return false;
          const sr = cur.shadowRoot;
          if (sr?.slotAssignment === 'manual') return false;
          if (sr?.childNodes) {
            if (sr.childNodes.length > 128 - enqueued) return false;
            for (let i = sr.childNodes.length - 1; i >= 0; i--) if (!pushObs(sr.childNodes[i])) return false;
          }
          if (cur.childNodes) {
            if (cur.childNodes.length > 128 - enqueued) return false;
            for (let i = cur.childNodes.length - 1; i >= 0; i--) if (!pushObs(cur.childNodes[i])) return false;
          }
        }
      }
      return false;
    };
    const hasNonEmptyDomOverride = (node, directAttr, refAttr, refProp) => {
      const direct = readAttr(node, directAttr);
      if (direct.overflow) return false;
      if (direct.value.trim()) return true;
      const rn = node.getRootNode?.() ?? document;
      const rawAttr = readAttr(node, refAttr);
      if (!rawAttr.overflow && rawAttr.value.trim() && typeof rn.getElementById === 'function') {
        const ids = rawAttr.value.trim().split(/\s+/).filter(Boolean);
        if (ids.length <= 64) {
          for (const id of ids) {
            const refEl = rn.getElementById(id);
            if (refEl && hasObservableNodeText(refEl, node)) return true;
          }
        }
      }
      const list = node?.[refProp];
      if (list && typeof list.length === 'number' && list.length <= 64) {
        for (let i = 0; i < list.length; i++) {
          if (list[i] && hasObservableNodeText(list[i], node)) return true;
        }
      }
      return false;
    };
    const hasObservableCustomGroupName = (node) => !isDefinedCustomEl(node) || hasNonEmptyDomOverride(node, 'aria-label', 'aria-labelledby', 'ariaLabelledByElements');
    const hasObservableCustomSemantics = (node) => !isDefinedCustomEl(node) || Boolean(
      String(node.getAttribute?.('role') ?? '').trim()
      && hasObservableCustomGroupName(node)
      && hasNonEmptyDomOverride(node, 'aria-description', 'aria-describedby', 'ariaDescribedByElements'),
    );
    const openClosed = (el) => {
      if (el.nodeType !== 1 || el.shadowRoot || (el.namespaceURI && el.namespaceURI !== html)) return null;
      try { return getClosed.call(globalThis.chrome.dom, el) ?? null; } catch { return 'error'; }
    };
    const state = {
      token, docToken, armedAt: now, timer: null, excluded: false, hadClosed: new Set(), hadOpenInClosed: new Set(),
      observedOpen: new Set(), observedClosed: new Set(), observedLabelRoots: new Set(), labelDeps: new Set(), forLabels: new Map(),
      preReaderLabelNodes: new Set(), preReaderLabelAncestors: new Set(), hasOpenFields: false,
      closedHostAncestors: new Set(), closedHostAncestorIds: new Set(), closedLabelAncestors: new Set(), lightMarked: new Set(),
      closedFields: [], closedLabelTargets: new Set(), closedPrimaryTargets: new Set(), closedOrdinaryDescTargets: new Set(),
      dynamicContentSelectors: new Map(), conditionalStaticRules: new Map(), opaqueRoots: new Set(), partDynamicRoots: new Set(), slottedDynamicRoots: new Set(), benignKeyframes: new Set(), unsafeKeyframes: new Set(), cssOpaque: false, labelCssMayCrossElements: false, hasUnsafeKeyframes: false, observers, listeners, tainted: false, hasClosedRoots: false,
      overflow: false, budget: 0, onHostChange: null, onLightMarkerChange: null, onPreReaderMutation: null, onLabelDepMutation: null, isSecretClosedField: null, readClosedLabelTargets: null, strongDescRe, re,
    };
    const composedParent = (node) => node?.assignedSlot ?? node?.parentNode ?? node?.host ?? null;
    const hasMarkedAncestor = (node) => {
      let cur = node;
      let hops = 0;
      while (cur && ++hops <= 200) {
        if (isMarked(cur)) return true;
        cur = composedParent(cur);
      }
      return hops > 200;
    };
    const hitsLabelDep = (node) => {
      let cur = node;
      let hops = 0;
      while (cur && ++hops <= 200) {
        if (state.labelDeps.has(cur)) return true;
        cur = composedParent(cur);
      }
      return hops > 200;
    };
    const ANIM_EVENTS = ['animationstart', 'animationiteration', 'animationend', 'animationcancel', 'transitionrun', 'transitionstart', 'transitionend', 'transitioncancel'];
    const CSS_CLOSED_AFFECTING = new Set(['content', 'display', 'visibility', 'content-visibility', 'all', 'counter-reset', 'counter-increment', 'counter-set', 'quotes']);
    const CSS_CLOSED_COUNTER_PROPS = new Set(['counter-reset', 'counter-increment', 'counter-set', 'quotes']);
    const onClosedAnimEvent = (ev) => {
      if (state.overflow || state.tainted) return;
      if (state.closedFields.length === 0 && state.closedLabelTargets.size === 0) return;
      const evType = String(ev?.type ?? '');
      const pseudo = String(ev?.pseudoElement ?? '');
      const isPseudo = pseudo === '::before' || pseudo === '::after' || pseudo === '::marker';
      if (evType.startsWith('transition') && !isPseudo) {
        const prop = String(ev?.propertyName ?? '').toLowerCase();
        if (prop && !prop.startsWith('--') && !CSS_CLOSED_AFFECTING.has(prop)) return;
      } else if (evType.startsWith('animation') && !isPseudo) {
        const animName = String(ev?.animationName ?? '');
        if (!state.cssOpaque && animName && state.benignKeyframes.has(animName) && !state.unsafeKeyframes.has(animName)) return;
      }
      const target = ev?.target;
      if (!target || state.observedClosed.has(target.getRootNode?.()) || state.closedHostAncestors.has(target) || state.closedLabelAncestors.has(target) || hitsLabelDep(target)) {
        state.tainted = true;
      }
    };
    const onClosedSlotChange = () => { state.tainted = true; };
    const CSS_CLOSED_CROSS_SEL_RE = /[+~]|:has\(|:nth-(?:child|last-child|of-type|last-of-type)\b/i;
    const CSS_CLOSED_PART_SEL_RE = /::part\s*\(/i;
    const CSS_CLOSED_SLOTTED_SEL_RE = /::slotted\s*\(/i;
    const CSS_CLOSED_HOST_SEL_RE = /:host(?:-context)?\b/i;
    const CSS_CLOSED_STATE_PSEUDO_RE = /:(?:focus-within|focus-visible|focus|hover|active|checked|indeterminate|user-valid|user-invalid|valid|invalid|in-range|out-of-range|placeholder-shown|-webkit-autofill|autofill|target|visited|empty|blank|popover-open|open|modal|fullscreen|playing|paused|seeking|buffering|stalled|muted|volume-locked|picture-in-picture|current|past|future)(?![a-zA-Z0-9_-])|:state\s*\(/i;
    const CSS_CLOSED_STATE_STRIP_RE = /:(?:focus-within|focus-visible|focus|hover|active|checked|indeterminate|user-valid|user-invalid|valid|invalid|in-range|out-of-range|placeholder-shown|-webkit-autofill|autofill|target|visited|empty|blank|popover-open|open|modal|fullscreen|playing|paused|seeking|buffering|stalled|muted|volume-locked|picture-in-picture|current|past|future)(?![a-zA-Z0-9_-])|:state\s*\([^)]*\)/gi;
    const CSS_CLOSED_DYNAMIC_RE = /\b(?:var|attr|counter|counters|open-quote|close-quote|no-open-quote|no-close-quote)\s*\(?/i;
    const CSS_CLOSED_PURE_STATIC_RE = /^(?:\s*(?:\x22(?:[^\x22\\]|\\.)*\x22|\x27(?:[^\x27\\]|\\.)*\x27))+\s*$/;
    const isClosedDynamicCssContent = (raw) => {
      if (typeof raw !== 'string' || !raw) return false;
      const trimmed = raw.trim().toLowerCase();
      if (!trimmed || trimmed === 'none' || trimmed === 'normal') return false;
      if (raw.length > 128) return true;
      return CSS_CLOSED_DYNAMIC_RE.test(trimmed);
    };
    const extractClosedStaticCssText = (raw) => String(raw ?? '').replace(/\\([\x22\x27\\])/g, '$1').replace(/[\x22\x27]/g, ' ').replace(/\s+/g, ' ').trim();
    const CSS_CLOSED_RULE_MAX = 5_000;
    const CSS_CLOSED_WORK_MAX = 20_000;
    const CSS_CLOSED_DYN_SEL_MAX = 64;
    const CSS_CLOSED_DYN_SEL_CHARS_MAX = 4_096;
    const CSS_CLOSED_MATCH_MAX = 10_000;
    const closedCssDeadlineAt = Date.now() + 250;
    state.phaseDeadlineAt = now + 1_500;
    state.closedCssMatchCount = 0;
    state.closedGenCache = new Map();
    let closedCssRuleCount = 0;
    let closedCssWorkCount = 0;
    let closedCssDynSelCount = 0;
    let closedCssDynSelChars = 0;
    const closedCssSheetCache = new Map();
    const isClosedLayerBlockRule = (r) => Boolean(
      (typeof globalThis.CSSLayerBlockRule === 'function' && r instanceof globalThis.CSSLayerBlockRule)
      || r?.constructor?.name === 'CSSLayerBlockRule',
    );
    const collectClosedContentRules = (root) => {
      if (!root || state.dynamicContentSelectors.has(root)) return;
      const sels = [];
      const condStatic = [];
      state.dynamicContentSelectors.set(root, sels);
      state.conditionalStaticRules.set(root, condStatic);
      const sheets = [];
      try { if (root.styleSheets) for (let i = 0; i < root.styleSheets.length; i++) if (root.styleSheets[i]) sheets.push(root.styleSheets[i]); } catch { state.cssOpaque = true; state.labelCssMayCrossElements = true; state.opaqueRoots.add(root); }
      try { if (root.adoptedStyleSheets) for (let i = 0; i < root.adoptedStyleSheets.length; i++) if (root.adoptedStyleSheets[i]) sheets.push(root.adoptedStyleSheets[i]); } catch { state.cssOpaque = true; state.labelCssMayCrossElements = true; state.opaqueRoots.add(root); }
      const visitedSheets = new Set();
      const analyzeSheet = (sheet, importDepth = 0) => {
        const cached = closedCssSheetCache.get(sheet);
        if (cached) return cached;
        const summary = { opaque: false, cross: false, partDynamic: false, slottedDynamic: false, unsafeKeyframes: false, unsafeKfNames: [], benignKfNames: [], dynamicSels: [], condStaticRules: [] };
        if (importDepth > 4 || visitedSheets.has(sheet)) {
          summary.opaque = true;
          summary.cross = true;
          return summary;
        }
        visitedSheets.add(sheet);
        let rules;
        try { rules = sheet.cssRules; } catch {
          summary.opaque = true;
          summary.cross = true;
          closedCssSheetCache.set(sheet, summary);
          return summary;
        }
        const walk = (ruleList, parentSel = '', inConditional = false, depth = 0) => {
          if (!ruleList || summary.opaque) return;
          if (depth > 16) { summary.opaque = true; summary.cross = true; return; }
          for (let i = 0; i < ruleList.length; i++) {
            if (++closedCssRuleCount > CSS_CLOSED_RULE_MAX || ++closedCssWorkCount > CSS_CLOSED_WORK_MAX || ((closedCssWorkCount & 63) === 0 && Date.now() > closedCssDeadlineAt)) {
              summary.opaque = true;
              summary.cross = true;
              return;
            }
            const rule = ruleList[i];
            if (!rule) continue;
            if (rule.type === 3) {
              const impSheet = rule.styleSheet;
              if (impSheet && importDepth < 4 && !visitedSheets.has(impSheet)) {
                const sub = analyzeSheet(impSheet, importDepth + 1);
                if (sub.opaque) summary.opaque = true;
                if (sub.cross) summary.cross = true;
                if (sub.partDynamic) summary.partDynamic = true;
                if (sub.slottedDynamic) summary.slottedDynamic = true;
                if (sub.unsafeKeyframes) summary.unsafeKeyframes = true;
                for (const nm of sub.unsafeKfNames) summary.unsafeKfNames.push(nm);
                for (const nm of sub.benignKfNames) summary.benignKfNames.push(nm);
                for (const sel of sub.dynamicSels) summary.dynamicSels.push(sel);
                for (const cr of sub.condStaticRules) summary.condStaticRules.push(cr);
              } else {
                summary.opaque = true;
                summary.cross = true;
              }
              continue;
            }
            if (rule.type === 7) {
              const kfs = rule.cssRules;
              let unsafeKf = !kfs || kfs.length === 0;
              if (!unsafeKf) {
                for (let k = 0; k < kfs.length; k++) {
                  if (++closedCssWorkCount > CSS_CLOSED_WORK_MAX || ((closedCssWorkCount & 63) === 0 && Date.now() > closedCssDeadlineAt)) {
                    summary.opaque = true;
                    summary.cross = true;
                    return;
                  }
                  const kf = kfs[k];
                  if (!kf?.style || kf.style.length === 0) { unsafeKf = true; break; }
                  for (let j = 0; j < kf.style.length; j++) {
                    if (++closedCssWorkCount > CSS_CLOSED_WORK_MAX) { summary.opaque = true; summary.cross = true; return; }
                    const prop = String(kf.style[j] ?? '').toLowerCase();
                    if (prop.startsWith('--') || CSS_CLOSED_AFFECTING.has(prop)) { unsafeKf = true; break; }
                  }
                  if (unsafeKf) break;
                }
              }
              if (unsafeKf) {
                summary.unsafeKeyframes = true;
                if (typeof rule.name === 'string' && rule.name) summary.unsafeKfNames.push(rule.name);
              } else if (typeof rule.name === 'string' && rule.name) {
                summary.benignKfNames.push(rule.name);
              }
              continue;
            }
            const sel = typeof rule.selectorText === 'string' ? rule.selectorText : '';
            const fullSel = parentSel && sel ? (sel.includes('&') ? sel.replace(/&/g, parentSel) : `${parentSel} ${sel}`) : (sel || parentSel);
            if (rule.style && typeof rule.style.length === 'number') {
              let touchesAffecting = false;
              let touchesCounter = false;
              let touchesDynamicContent = false;
              let condStaticText = '';
              for (let j = 0; j < rule.style.length; j++) {
                if (++closedCssWorkCount > CSS_CLOSED_WORK_MAX || ((closedCssWorkCount & 63) === 0 && Date.now() > closedCssDeadlineAt)) {
                  summary.opaque = true;
                  summary.cross = true;
                  return;
                }
                const prop = String(rule.style[j] ?? '').toLowerCase();
                if (prop.startsWith('--') || CSS_CLOSED_AFFECTING.has(prop)) touchesAffecting = true;
                if (CSS_CLOSED_COUNTER_PROPS.has(prop)) touchesCounter = true;
                if (prop === 'all') {
                  touchesDynamicContent = true;
                } else if (prop === 'content') {
                  const val = String(rule.style.getPropertyValue?.(prop) ?? '');
                  const trimmedVal = val.trim().toLowerCase();
                  const hasNonEmptyContent = Boolean(trimmedVal && trimmedVal !== 'none' && trimmedVal !== 'normal' && trimmedVal !== '""' && trimmedVal !== "''");
                  if (isClosedDynamicCssContent(val)) {
                    touchesDynamicContent = true;
                  } else if (hasNonEmptyContent && (inConditional || CSS_CLOSED_STATE_PSEUDO_RE.test(fullSel) || CSS_CLOSED_CROSS_SEL_RE.test(fullSel))) {
                    if (val.length <= 128 && CSS_CLOSED_PURE_STATIC_RE.test(val)) {
                      const staticText = extractClosedStaticCssText(val);
                      if (staticText && isPrimaryTextSecret(staticText)) touchesDynamicContent = true;
                      else if (staticText) condStaticText = condStaticText ? `${condStaticText} ${staticText}` : staticText;
                    } else {
                      touchesDynamicContent = true;
                    }
                  }
                }
              }
              if (touchesAffecting && (touchesCounter || !fullSel || CSS_CLOSED_CROSS_SEL_RE.test(fullSel) || CSS_CLOSED_PART_SEL_RE.test(fullSel) || CSS_CLOSED_SLOTTED_SEL_RE.test(fullSel) || CSS_CLOSED_HOST_SEL_RE.test(fullSel))) summary.cross = true;
              if ((touchesDynamicContent || condStaticText) && fullSel) {
                for (const part of fullSel.split(',')) {
                  if (CSS_CLOSED_PART_SEL_RE.test(part)) {
                    summary.partDynamic = true;
                    summary.cross = true;
                    continue;
                  }
                  if (CSS_CLOSED_SLOTTED_SEL_RE.test(part)) {
                    summary.slottedDynamic = true;
                    summary.cross = true;
                    continue;
                  }
                  const pos = /::?before\b/i.test(part) ? 'before' : 'after';
                  let base = part.replace(/::?(?:before|after|marker)\b/gi, '').trim();
                  if (CSS_CLOSED_STATE_PSEUDO_RE.test(base)) {
                    base = /:(?:not|is|where|has)\s*\(/i.test(base) ? '*' : base.replace(CSS_CLOSED_STATE_STRIP_RE, '').replace(/\s+/g, ' ').trim();
                  }
                  if (CSS_CLOSED_HOST_SEL_RE.test(base)) base = '*';
                  base = base || '*';
                  closedCssDynSelCount += 1;
                  closedCssDynSelChars += base.length + (touchesDynamicContent ? 0 : condStaticText.length);
                  if (closedCssDynSelCount > CSS_CLOSED_DYN_SEL_MAX || closedCssDynSelChars > CSS_CLOSED_DYN_SEL_CHARS_MAX) {
                    summary.opaque = true;
                    summary.cross = true;
                    state.dynamicSelsTruncated = true;
                    return;
                  }
                  if (touchesDynamicContent) summary.dynamicSels.push(base);
                  else summary.condStaticRules.push({ sel: base, text: condStaticText, pos });
                }
              }
            }
            if (rule.cssRules) {
              const nextCond = inConditional || (rule.type !== 1 && !isClosedLayerBlockRule(rule));
              walk(rule.cssRules, fullSel, nextCond, depth + 1);
            }
          }
        };
        walk(rules, '');
        closedCssSheetCache.set(sheet, summary);
        return summary;
      };
      for (const sheet of sheets) {
        const s = analyzeSheet(sheet);
        if (s.opaque) { state.cssOpaque = true; state.opaqueRoots.add(root); }
        if (s.cross) state.labelCssMayCrossElements = true;
        if (s.partDynamic) state.partDynamicRoots.add(root);
        if (s.slottedDynamic) state.slottedDynamicRoots.add(root);
        if (s.unsafeKeyframes) state.hasUnsafeKeyframes = true;
        for (const name of s.unsafeKfNames) { state.unsafeKeyframes.add(name); state.benignKeyframes.delete(name); }
        for (const name of s.benignKfNames) { if (!state.unsafeKeyframes.has(name)) state.benignKeyframes.add(name); }
        for (const sel of s.dynamicSels) sels.push(sel);
        for (const rule of s.condStaticRules) condStatic.push(rule);
      }
    };
    const hasClosedUnsafeAnimName = (styleObj) => {
      const names = String(styleObj?.animationName ?? '').trim();
      if (!names || names === 'none') return false;
      for (const rawName of names.split(',')) {
        const nm = rawName.trim();
        if (!nm || nm === 'none') continue;
        if (state.unsafeKeyframes.has(nm) || !state.benignKeyframes.has(nm)) return true;
      }
      return false;
    };
    const inspectClosedGeneratedContent = (el, onStaticText = null, onAfterStaticText = null) => {
      if (!el || el.nodeType !== 1) return false;
      if (Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
      if (state.dynamicSelsTruncated) { state.cssOpaque = true; return true; }
      const rn = el.getRootNode?.() ?? document;
      collectClosedContentRules(rn);
      if (state.opaqueRoots.has(rn) || state.dynamicSelsTruncated) return true;
      let entry = state.closedGenCache?.get(el);
      if (!entry) {
        entry = { tainted: false, beforeTexts: [], afterTexts: [] };
        if (rn !== document && rn.nodeType === 11 && el.hasAttribute?.('part')) {
          let ancRoot = rn.host?.getRootNode?.() ?? null;
          let ancHops = 0;
          while (ancRoot && ++ancHops <= 64) {
            collectClosedContentRules(ancRoot);
            if (state.opaqueRoots.has(ancRoot) || state.partDynamicRoots.has(ancRoot)) {
              entry.tainted = true;
              break;
            }
            ancRoot = ancRoot.host?.getRootNode?.() ?? null;
          }
          if (ancHops > 64) entry.tainted = true;
        }
        if (!entry.tainted && el.assignedSlot) {
          let slotCur = el.assignedSlot;
          let slotHops = 0;
          while (slotCur && ++slotHops <= 64) {
            const slotRoot = slotCur.getRootNode?.();
            if (slotRoot) {
              collectClosedContentRules(slotRoot);
              if (state.opaqueRoots.has(slotRoot) || state.slottedDynamicRoots.has(slotRoot)) {
                entry.tainted = true;
                break;
              }
            }
            slotCur = slotCur.assignedSlot;
          }
          if (slotHops > 64) entry.tainted = true;
        }
        if (!entry.tainted && el.parentNode && state.hadClosed.has(el.parentNode)) {
          const parentClosed = openClosed(el.parentNode);
          if (parentClosed === 'error') {
            entry.tainted = true;
          } else if (parentClosed) {
            collectClosedContentRules(parentClosed);
            if (state.opaqueRoots.has(parentClosed) || state.slottedDynamicRoots.has(parentClosed)) entry.tainted = true;
          }
        }
        const sels = !entry.tainted ? state.dynamicContentSelectors.get(rn) : null;
        if (sels && sels.length > 0 && typeof el.matches === 'function') {
          for (const sel of sels) {
            if (++state.closedCssMatchCount > CSS_CLOSED_MATCH_MAX) { entry.tainted = true; break; }
            if ((state.closedCssMatchCount & 63) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
            try { if (el.matches(sel)) { entry.tainted = true; break; } } catch { entry.tainted = true; break; }
          }
        }
        if (!entry.tainted) {
          const seenStatic = new Set();
          const recordStatic = (pos, text) => {
            if (!text) return;
            const key = `${pos}:${text}`;
            if (seenStatic.has(key)) return;
            seenStatic.add(key);
            if (pos === 'after') entry.afterTexts.push(text);
            else entry.beforeTexts.push(text);
          };
          let elAnimChecked = false;
          let elAnimUnsafe = false;
          const checkElAnim = () => {
            if (elAnimChecked) return elAnimUnsafe;
            elAnimChecked = true;
            if (typeof globalThis.getComputedStyle !== 'function') return false;
            try { elAnimUnsafe = hasClosedUnsafeAnimName(globalThis.getComputedStyle(el)); } catch { elAnimUnsafe = true; }
            return elAnimUnsafe;
          };
          const condStatic = state.conditionalStaticRules.get(rn);
          if (condStatic && condStatic.length > 0 && typeof el.matches === 'function') {
            for (const rule of condStatic) {
              if (++state.closedCssMatchCount > CSS_CLOSED_MATCH_MAX) { entry.tainted = true; break; }
              if ((state.closedCssMatchCount & 63) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
              let matchedRule = false;
              try { matchedRule = Boolean(el.matches(rule.sel)); } catch { entry.tainted = true; break; }
              if (matchedRule) {
                if (checkElAnim() || rule.text.length > 128) { entry.tainted = true; break; }
                recordStatic(rule.pos, rule.text);
              }
            }
          }
          if (!entry.tainted && typeof globalThis.getComputedStyle === 'function') {
            for (const pseudo of ['::before', '::after', '::marker']) {
              try {
                const pStyle = globalThis.getComputedStyle(el, pseudo);
                const raw = pStyle?.content;
                if (typeof raw !== 'string' || !raw || raw === 'none' || raw === 'normal') continue;
                if (raw.length > 128 || checkElAnim() || hasClosedUnsafeAnimName(pStyle) || isClosedDynamicCssContent(raw)) {
                  entry.tainted = true;
                  break;
                }
                recordStatic(pseudo === '::after' ? 'after' : 'before', extractClosedStaticCssText(raw));
              } catch { entry.tainted = true; break; }
            }
          }
        }
        if (entry.tainted) {
          entry.beforeTexts.length = 0;
          entry.afterTexts.length = 0;
        }
        state.closedGenCache?.set(el, entry);
      }
      if (entry.tainted) return true;
      for (const txt of entry.beforeTexts) {
        if (typeof onStaticText === 'function' && onStaticText(txt) === false) return true;
      }
      for (const txt of entry.afterTexts) {
        if (typeof onAfterStaticText === 'function') {
          if (onAfterStaticText(txt) === false) return true;
        } else if (typeof onStaticText === 'function') {
          if (onStaticText(txt) === false) return true;
        }
      }
      return false;
    };
    const closedWatchAttrSet = new Set(closedWatchAttrs);
    const labelWatchAttrSet = new Set(labelWatchAttrs);
    const onLabelDepMutation = (records) => {
      for (const rec of records) {
        if (state.overflow || state.tainted) return;
        if (rec.type === 'attributes') {
          const target = rec.target;
          // Scope light-DOM/open-shadow attribute invalidations to closed-host ancestors, actual closed label deps/ancestors, slotting into closed hosts, stylesheets, cross-element CSS on closed labels, or IDREFs targeting closed-host ancestors (Round 21 P2-4).
          if (
            state.hadClosed.has(target)
            || state.closedHostAncestors.has(target)
            || state.closedLabelAncestors.has(target)
            || hitsLabelDep(target)
          ) {
            state.tainted = true;
            return;
          }
          if (rec.attributeName === 'slot' && target?.parentNode && state.hadClosed.has(target.parentNode)) {
            state.tainted = true;
            return;
          }
          if ((state.closedFields.length > 0 || state.closedLabelTargets.size > 0) && (target?.tagName === 'STYLE' || target?.tagName === 'LINK')) {
            state.tainted = true;
            return;
          }
          if (
            state.closedHostAncestorIds.size > 0
            && (rec.attributeName === 'aria-labelledby' || rec.attributeName === 'aria-describedby' || rec.attributeName === 'for' || rec.attributeName === 'aria-owns')
          ) {
            const raw = target?.getAttribute?.(rec.attributeName);
            if (raw != null) {
              const str = String(raw);
              if (str.length > ATTR_MAX) { state.tainted = true; return; }
              const ids = str.split(/\s+/).filter(Boolean);
              if (ids.length > 64 || ids.some((id) => state.closedHostAncestorIds.has(id))) { state.tainted = true; return; }
            }
          }
          if (state.closedLabelTargets.size > 0 && (state.labelCssMayCrossElements || state.cssOpaque)) {
            state.tainted = true;
            return;
          }
          continue;
        }
        if (hitsLabelDep(rec.target)) {
          state.tainted = true;
          return;
        }
        if (rec.type === 'childList') {
          for (const n of rec.addedNodes) if (hitsLabelDep(n)) { state.tainted = true; return; }
          for (const n of rec.removedNodes) if (hitsLabelDep(n)) { state.tainted = true; return; }
        }
      }
    };
    state.onLabelDepMutation = onLabelDepMutation;
    const onClosedMutation = (records) => {
      for (const rec of records) {
        if (state.overflow || state.tainted) return;
        if (rec.type === 'childList') { state.tainted = true; return; }
        if (rec.type === 'attributes') {
          if (closedWatchAttrSet.has(rec.attributeName) || state.closedFields.length > 0 || state.closedLabelTargets.size > 0 || hitsLabelDep(rec.target)) {
            state.tainted = true;
            return;
          }
          continue;
        }
        if (rec.type === 'characterData') {
          // Allow harmless closed-shadow text updates (e.g. clocks/counters) that do not touch labels, titles, or fields (Round 14 P2-4).
          let cur = rec.target;
          let hops = 0;
          while (cur && ++hops <= 200) {
            if (state.labelDeps.has(cur) || isMarked(cur)) { state.tainted = true; return; }
            if (cur.nodeType === 1 && (cur.tagName === 'LABEL' || cur.tagName === 'TITLE' || isField(cur))) { state.tainted = true; return; }
            cur = composedParent(cur);
          }
          if (hops > 200) { state.tainted = true; return; }
        }
      }
    };
    state.onClosedMutation = onClosedMutation;
    const observeClosed = (root) => {
      if (!root || state.observedClosed.has(root)) return;
      if (typeof MutationObserver !== 'function') { state.tainted = true; return; }
      if (root.nodeType === 11 && root.slotAssignment === 'manual') { state.tainted = true; return; }
      state.observedClosed.add(root);
      const mo = new MutationObserver(onClosedMutation);
      mo.observe(root, { attributes: true, attributeOldValue: false, characterData: true, childList: true, subtree: true });
      observers.push({ mo, kind: 'closed' });
      if (typeof root.addEventListener === 'function') {
        root.addEventListener('slotchange', onClosedSlotChange, true);
        listeners.push({ target: root, type: 'slotchange', fn: onClosedSlotChange });
        for (const evType of ANIM_EVENTS) {
          root.addEventListener(evType, onClosedAnimEvent, { capture: true, passive: true });
          listeners.push({ target: root, type: evType, fn: onClosedAnimEvent });
        }
      }
      collectClosedContentRules(root);
    };
    // Continuously observe external roots (document + open shadow roots) that supply labels or slotted nodes to closed-root fields (Round 8 P1-1, P1-2).
    const observeLabelRoot = (root) => {
      if (!root || state.observedClosed.has(root) || state.observedLabelRoots.has(root)) return;
      if (typeof MutationObserver !== 'function') { state.tainted = true; return; }
      state.observedLabelRoots.add(root);
      const mo = new MutationObserver(onLabelDepMutation);
      mo.observe(root, { attributes: true, attributeOldValue: false, characterData: true, childList: true, subtree: true });
      observers.push({ mo, kind: 'label' });
      if (typeof root.addEventListener === 'function') {
        root.addEventListener('slotchange', onClosedSlotChange, true);
        listeners.push({ target: root, type: 'slotchange', fn: onClosedSlotChange });
        for (const evType of ANIM_EVENTS) {
          root.addEventListener(evType, onClosedAnimEvent, { capture: true, passive: true });
          listeners.push({ target: root, type: evType, fn: onClosedAnimEvent });
        }
      }
      collectClosedContentRules(root);
    };
    const registerClosedLabelDep = (node, trackDeps) => {
      if (!trackDeps || !node) return;
      state.labelDeps.add(node);
      const rn = node.getRootNode?.();
      if (rn && (rn === document || rn.nodeType === 11)) observeLabelRoot(rn);
    };
    const isHiddenInput = (node) => node?.nodeType === 1 && node.tagName === 'INPUT' && getShort(node, 'type') === 'hidden';
    const isValueBearingControl = (node) => node?.nodeType === 1 && !isHiddenInput(node) && (node.tagName === 'INPUT' || node.tagName === 'TEXTAREA' || node.tagName === 'SELECT' || node.tagName === 'PROGRESS' || node.tagName === 'METER' || isEditable(node) || isField(node));
    const blockBoundaryTags = new Set(['DIV', 'P', 'LI', 'DT', 'DD', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'SECTION', 'HEADER', 'FOOTER', 'ARTICLE', 'ASIDE', 'MAIN', 'NAV', 'TR', 'TD', 'TH', 'BLOCKQUOTE', 'PRE', 'FIGCAPTION', 'LEGEND', 'BR', 'HR', 'LABEL']);
    const isBlockBoundary = (el) => {
      if (el?.nodeType !== 1) return false;
      if (blockBoundaryTags.has(el.tagName)) return true;
      try {
        const d = typeof globalThis.getComputedStyle === 'function' ? globalThis.getComputedStyle(el)?.display : el.style?.display;
        if (typeof d === 'string' && d && !d.startsWith('inline') && d !== 'contents') return true;
      } catch {}
      return false;
    };
    const readClosedLabelTargets = (targets, textLike, trackDeps = true, subjectEl = null, customMatcher = null, outInfo = null, allowPassiveCardOrdinary = false) => {
      const matcher = customMatcher || re;
      const inlineMatcher = allowPassiveCardOrdinary && strongDescRe ? strongDescRe : matcher;
      let totalChars = 0;
      let buf = '';
      let sepBuf = '';
      let matched = false;
      if (textLike && subjectEl && inspectClosedGeneratedContent(subjectEl, (txt) => {
        if (allowPassiveCardOrdinary ? isPrimaryTextSecret(txt) : matchesBoundedText(txt, matcher)) matched = true;
        return true;
      })) matched = true;
      let collectText = Boolean(textLike && !matched);
      const feed = (piece, sep = false) => {
        if (!piece || !collectText) return true;
        if (totalChars + piece.length > LABEL_TEXT_MAX) return false;
        totalChars += piece.length;
        buf += piece;
        sepBuf += sep && sepBuf && !/\s$/.test(sepBuf) && !/^\s/.test(piece) ? ` ${piece}` : piece;
        return true;
      };
      const feedBoundary = (rendered) => {
        if (!collectText) return true;
        if (rendered && totalChars > 0) return feed(' ', false);
        if (sepBuf && !/\s$/.test(sepBuf)) sepBuf += ' ';
        return true;
      };
      const seen = new Set();
      let enqueued = state.budget;
      const pushClosedStack = (tStack, item) => {
        if (++enqueued > maxNodes || ((enqueued & 63) === 0 && Date.now() > state.phaseDeadlineAt)) {
          state.overflow = true;
          return false;
        }
        tStack.push(item);
        return true;
      };
      for (const t of targets) {
        if (state.overflow) return true;
        registerClosedLabelDep(t, trackDeps);
        if (isMarked(t) || hasMarkedAncestor(t)) return true;
        if (totalChars > 0 && !feedBoundary(true)) return true;
        const tStack = [];
        if (!pushClosedStack(tStack, t)) return true;
        while (tStack.length && !state.overflow) {
          const cur = tStack.pop();
          if (!cur) continue;
          if (typeof cur.__impeccableAfterText === 'string') {
            if (++state.budget > maxNodes || ((state.budget & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; return true; }
            if (collectText && !feed(cur.__impeccableAfterText, true)) return true;
            continue;
          }
          if (seen.has(cur)) continue;
          seen.add(cur);
          if (++state.budget > maxNodes || ((state.budget & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; return true; }
          if (isMarked(cur) || hasMarkedAncestor(cur)) return true;
          if (cur === subjectEl) continue;
          if (isHiddenInput(cur)) {
            registerClosedLabelDep(cur, trackDeps);
            continue;
          }
          if (isValueBearingControl(cur)) {
            registerClosedLabelDep(cur, trackDeps);
            return true;
          }
          registerClosedLabelDep(cur, trackDeps);
          if (cur.nodeType === 3) {
            if (!collectText) continue;
            const len = typeof cur.length === 'number' ? cur.length : String(cur.nodeValue ?? '').length;
            if (totalChars + len > LABEL_TEXT_MAX) return true;
            const piece = typeof cur.substringData === 'function' ? cur.substringData(0, len) : String(cur.nodeValue ?? '');
            if (!feed(piece, true)) return true;
            if (matched && !trackDeps) return true;
          } else if (cur.nodeType === 1) {
            if (!hasObservableCustomGroupName(cur)) return true;
            if (cur !== t && !feedBoundary(isBlockBoundary(cur))) return true;
            // Follow transitive accessible-name references (`aria-labelledby`, `aria-describedby`, `*Elements`) inside closed/native labels (Round 17 P1-2).
            const curRoot = cur.getRootNode?.() ?? document;
            for (const attr of ['aria-labelledby', 'aria-describedby']) {
              const full = String(cur.getAttribute?.(attr) ?? '');
              if (full.length > 4_096) return true;
              const ids = full.split(/\s+/).filter(Boolean);
              if (ids.length > 64) return true;
              for (const id of ids) {
                const refEl = typeof curRoot.getElementById === 'function' ? curRoot.getElementById(id) : null;
                if (refEl && !seen.has(refEl) && !pushClosedStack(tStack, refEl)) return true;
              }
            }
            for (const prop of ['ariaLabelledByElements', 'ariaDescribedByElements']) {
              const list = cur?.[prop];
              if (list && typeof list.length === 'number') {
                if (list.length > 64) return true;
                for (let i = list.length - 1; i >= 0; i--) if (list[i] && !seen.has(list[i]) && !pushClosedStack(tStack, list[i])) return true;
              }
            }
            const afterClosedTexts = [];
            if (collectText) {
              let genOverflow = false;
              if (inspectClosedGeneratedContent(cur, (txt) => {
                if (!feed(txt, true)) { genOverflow = true; return false; }
                return true;
              }, (txt) => {
                afterClosedTexts.push(txt);
                return true;
              })) {
                if (genOverflow) return true;
                matched = true;
                collectText = false;
              }
              for (let ai = afterClosedTexts.length - 1; ai >= 0; ai--) if (!pushClosedStack(tStack, { __impeccableAfterText: afterClosedTexts[ai] })) return true;
              for (const k of ['aria-label', 'title', 'aria-description']) {
                const a = readAttr(cur, k);
                if (a.overflow) return true;
                if (a.value) {
                  if (!matched && matchesBoundedText(a.value, inlineMatcher)) { matched = true; collectText = false; }
                  if (!feed(` ${a.value} `, true)) return true;
                }
              }
              if (cur.tagName === 'IMG') {
                const altAttr = readAttr(cur, 'alt');
                if (altAttr.overflow) return true;
                if (altAttr.value) {
                  if (!matched && matchesBoundedText(altAttr.value, inlineMatcher)) { matched = true; collectText = false; }
                  if (!feed(` ${altAttr.value} `, true)) return true;
                }
              }
              if (matched && !trackDeps) return true;
            }
            if (cur.tagName === 'SLOT' && typeof cur.assignedNodes === 'function') {
              const slotRoot = cur.getRootNode?.();
              if (slotRoot?.nodeType === 11 && slotRoot.slotAssignment === 'manual') return true;
              const slotHost = slotRoot?.host;
              if (slotHost) registerClosedLabelDep(slotHost, trackDeps);
              const assigned = cur.assignedNodes({ flatten: true });
              if (assigned.length > 0) {
                if (assigned.length > maxNodes - enqueued) { state.overflow = true; return true; }
                if (!feedBoundary(false)) return true;
                for (let i = assigned.length - 1; i >= 0; i--) {
                  const node = assigned[i];
                  registerClosedLabelDep(node, trackDeps);
                  if (node?.parentElement) registerClosedLabelDep(node.parentElement, trackDeps);
                  if (!pushClosedStack(tStack, node)) return true;
                }
                continue;
              }
            }
            const subOpen = cur.shadowRoot;
            const subClosed = subOpen ? null : openClosed(cur);
            if (subClosed === 'error') { state.tainted = true; return true; }
            const subShadow = subOpen || subClosed;
            if (subShadow) {
              if (subShadow.slotAssignment === 'manual') return true;
              if (trackDeps) {
                if (subClosed) observeClosed(subClosed);
                else observeLabelRoot(subOpen);
                state.labelDeps.add(subShadow);
              }
              if (!feedBoundary(false)) return true;
              const subKids = subShadow.childNodes;
              if (subKids && subKids.length > 0) {
                if (subKids.length > maxNodes - enqueued) { state.overflow = true; return true; }
                for (let i = subKids.length - 1; i >= 0; i--) if (!pushClosedStack(tStack, subKids[i])) return true;
              }
              continue;
            }
            const kids = cur.childNodes;
            if (kids && kids.length > 0) {
              if (kids.length > maxNodes - enqueued) { state.overflow = true; return true; }
              for (let i = kids.length - 1; i >= 0; i--) if (!pushClosedStack(tStack, kids[i])) return true;
            }
          }
        }
        if (state.overflow) return true;
      }
      if (textLike && !matched && matcher) {
        const checkNorm = allowPassiveCardOrdinary ? isPrimaryNormSecret : (nv) => matcher.test(nv);
        if ((buf && checkNorm(norm(buf))) || (sepBuf && checkNorm(norm(sepBuf)))) matched = true;
      }
      if (outInfo) {
        const isOrdBuf = (txt, allowPersonName) => {
          if (!txt || txt.length > 200) return false;
          const nv = norm(txt);
          return Boolean(isOrdinaryNorm(nv, allowPersonName) || isPassiveCardOrdinaryNorm(nv));
        };
        outInfo.isOrdinary = Boolean(!matched && (isOrdBuf(buf, true) || isOrdBuf(sepBuf, true)));
        outInfo.isOrdinaryAddress = Boolean(!matched && (isOrdBuf(buf, false) || isOrdBuf(sepBuf, false)));
      }
      return matched;
    };
    state.readClosedLabelTargets = readClosedLabelTargets;
    const isSecretClosedField = (el, trackDeps = true) => {
      if (isMarked(el)) return true;
      if (el.tagName === 'INPUT' && getShort(el, 'type') === 'password') return true;
      const ac = readAttr(el, 'autocomplete');
      if (ac.overflow) return true;
      const tokens = ac.value.toLowerCase().split(/\s+/);
      if (tokens.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return true;
      const textLike = isTextLike(el);
      if (textLike && !hasObservableCustomSemantics(el)) return true;
      let ordinaryAttr = false;
      let ordinaryAddressAttr = false;
      let broadCardIdent = false;
      if (textLike && re) {
        for (const k of ['name', 'id', 'placeholder', 'aria-label']) {
          const a = readAttr(el, k);
          if (a.overflow) return true;
          if (a.value) {
            if (k === 'name' || k === 'id') {
              if (matchesBoundedText(a.value, strongDescRe)) return true;
              if (matchesBoundedText(a.value, re)) broadCardIdent = true;
            } else if (isPrimaryTextSecret(a.value)) {
              return true;
            }
            if (k !== 'id' && a.value.length <= 200) {
              const nv = norm(a.value);
              const passiveOrd = isPassiveCardOrdinaryNorm(nv);
              if (isOrdinaryNorm(nv, true) || passiveOrd) ordinaryAttr = true;
              if (isOrdinaryNorm(nv, false) || passiveOrd) ordinaryAddressAttr = true;
            }
          }
        }
      }
      const CLOSED_TARGETS_MAX = 64;
      const primaryTargets = [];
      const primarySet = new Set();
      const descTargets = [];
      const descSet = new Set();
      const groupTargets = [];
      const groupSet = new Set();
      const addClosedTarget = (set, list, item) => {
        if (!item || set.has(item)) return true;
        if (list.length >= CLOSED_TARGETS_MAX) return false;
        set.add(item);
        list.push(item);
        return true;
      };
      const root = el.getRootNode?.() ?? document;
      const collectInto = (attr, prop, set, into, srcEl = el) => {
        const srcRoot = srcEl.getRootNode?.() ?? root;
        const full = String(srcEl.getAttribute?.(attr) ?? '');
        if (full.length > 4_096) return true;
        const ids = full.split(/\s+/).filter(Boolean);
        if (ids.length > 64) return true;
        for (const id of ids) {
          // Resolve IDs strictly within the element's own tree scope (never cross shadow boundaries to document, Round 12 P2-3).
          const t = typeof srcRoot.getElementById === 'function' ? srcRoot.getElementById(id) : null;
          if (t && !addClosedTarget(set, into, t)) return true;
        }
        const list = srcEl?.[prop];
        if (list && typeof list.length === 'number') {
          if (list.length > 64) return true;
          for (let i = 0; i < list.length; i++) if (list[i] && !addClosedTarget(set, into, list[i])) return true;
        }
        return false;
      };
      if (collectInto('aria-labelledby', 'ariaLabelledByElements', primarySet, primaryTargets)) return true;
      if (collectInto('aria-describedby', 'ariaDescribedByElements', descSet, descTargets)) return true;
      if (el.labels) {
        if (el.labels.length > CLOSED_TARGETS_MAX) return true;
        for (let i = 0; i < el.labels.length; i++) {
          if ((i & 31) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
          if (el.labels[i] && !addClosedTarget(primarySet, primaryTargets, el.labels[i])) return true;
        }
      }
      const elId = readAttr(el, 'id');
      if (elId.overflow) return true;
      if (elId.value) {
        const matchingLabels = state.forLabels.get(root)?.get(elId.value);
        if (matchingLabels) {
          if (matchingLabels.size > CLOSED_TARGETS_MAX) return true;
          for (const lbl of matchingLabels) if (!addClosedTarget(primarySet, primaryTargets, lbl)) return true;
        }
      }
      let ancLbl = composedParent(el);
      let lblHops = 0;
      const groupLabelEls = [];
      while (ancLbl && ++lblHops <= 100) {
        if ((lblHops & 15) === 0 && Date.now() > state.phaseDeadlineAt) { state.overflow = true; return true; }
        if (ancLbl.nodeType === 11) {
          if (ancLbl.slotAssignment === 'manual') return true;
          if (trackDeps && !state.observedClosed.has(ancLbl)) observeLabelRoot(ancLbl);
        } else if (ancLbl.nodeType === 1) {
          if (ancLbl.tagName === 'LABEL' && !addClosedTarget(primarySet, primaryTargets, ancLbl)) return true;
          const isFs = ancLbl.tagName === 'FIELDSET';
          const rToks = isFs ? [] : roleTokens(ancLbl);
          if (rToks === null) return true;
          if (isFs || (Array.isArray(rToks) && (rToks.includes('group') || rToks.includes('radiogroup')))) {
            if (!hasObservableCustomGroupName(ancLbl)) return true;
            if (trackDeps) registerClosedLabelDep(ancLbl, true);
            groupLabelEls.push(ancLbl);
            if (collectInto('aria-labelledby', 'ariaLabelledByElements', groupSet, groupTargets, ancLbl)) return true;
            if (isFs) {
              let fsKids = 0;
              for (let c = ancLbl.firstElementChild; c; c = c.nextElementSibling) {
                if (++fsKids > 512 || ((fsKids & 63) === 0 && Date.now() > state.phaseDeadlineAt)) return true;
                if (c.tagName === 'LEGEND' && !addClosedTarget(groupSet, groupTargets, c)) return true;
              }
            }
          }
        }
        ancLbl = composedParent(ancLbl);
      }
      if (lblHops > 100) return true;
      const primInfo = { isOrdinary: false, isOrdinaryAddress: false };
      if (readClosedLabelTargets(primaryTargets, textLike, trackDeps, el, null, primInfo, true)) return true;
      const ordinary = ordinaryAttr || primInfo.isOrdinary;
      const ordinaryAddress = ordinaryAddressAttr || primInfo.isOrdinaryAddress;
      if (broadCardIdent && !ordinaryAddress) return true;
      const descMatcher = ordinary ? strongDescRe : re;
      const groupMatcher = ordinaryAddress ? strongDescRe : re;
      if (textLike && re) {
        for (const k of ['title', 'aria-description']) {
          const a = readAttr(el, k);
          if (a.overflow || (a.value && matchesBoundedText(a.value, descMatcher))) return true;
        }
        for (const gEl of groupLabelEls) {
          const a = readAttr(gEl, 'aria-label');
          if (a.overflow || (a.value && matchesBoundedText(a.value, groupMatcher))) return true;
        }
      }
      if (descTargets.length > 0 && readClosedLabelTargets(descTargets, textLike, trackDeps, el, descMatcher)) return true;
      if (groupTargets.length > 0 && readClosedLabelTargets(groupTargets, textLike, trackDeps, el, groupMatcher)) return true;
      return false;
    };
    state.isSecretClosedField = isSecretClosedField;
    const isInLightMarked = (node) => {
      let cur = node;
      let hops = 0;
      while (cur && ++hops <= 200) {
        if (state.lightMarked.has(cur) || isMarked(cur)) return true;
        cur = composedParent(cur);
      }
      return hops > 200;
    };
    const onLightMarkerChange = (records) => {
      if (records && records.length > 0 && !state.overflow) state.tainted = true;
    };
    state.onLightMarkerChange = onLightMarkerChange;
    // Bridge light-DOM / open-shadow-DOM observation from t0 (synchronous with closed-root observation) until the reader tree guard completes and `verifyClosedGuardInExtWorld` drains & hands off, covering ALL controls' ARIA/label text and attribute dependencies with zero unobserved interval (Round 25 P1-1, Round 26 P1-1).
    const onPreReaderMutation = (records) => {
      for (const rec of records ?? []) {
        if (state.overflow || state.tainted) return;
        if (rec.type === 'childList') { state.tainted = true; return; }
        if (rec.type === 'attributes') {
          if (
            closedWatchAttrSet.has(rec.attributeName)
            || ((state.labelCssMayCrossElements || state.cssOpaque) && state.hasOpenFields)
            || state.preReaderLabelNodes.has(rec.target)
            || state.preReaderLabelAncestors.has(rec.target)
            || isMarked(rec.target)
            || isField(rec.target)
            || isCustomEl(rec.target)
            || rec.target?.tagName === 'LABEL'
            || rec.target?.tagName === 'LEGEND'
            || rec.target?.tagName === 'FIELDSET'
            || rec.target?.tagName === 'STYLE'
            || rec.target?.tagName === 'LINK'
          ) {
            state.tainted = true;
            return;
          }
          continue;
        }
        if (rec.type === 'characterData') {
          let cur = rec.target;
          let hops = 0;
          while (cur && ++hops <= 200) {
            if (state.preReaderLabelNodes.has(cur) || isMarked(cur)) { state.tainted = true; return; }
            if (cur.nodeType === 1 && (cur.tagName === 'LABEL' || cur.tagName === 'LEGEND' || cur.tagName === 'TITLE' || cur.tagName === 'STYLE' || isField(cur) || isCustomEl(cur))) { state.tainted = true; return; }
            cur = composedParent(cur);
          }
          if (hops > 200) { state.tainted = true; return; }
        }
      }
    };
    state.onPreReaderMutation = onPreReaderMutation;
    const observeStructure = (root) => {
      if (state.observedOpen.has(root)) return;
      if (typeof MutationObserver !== 'function') { state.tainted = true; return; }
      state.observedOpen.add(root);
      const mo = new MutationObserver(onHostChange);
      mo.observe(root, { childList: true, subtree: true });
      observers.push({ mo, kind: 'structure' });
      // Track light-DOM secret marker & password/autocomplete attribute changes continuously from the very first scan (Round 22 P1-1).
      const moMark = new MutationObserver(onLightMarkerChange);
      moMark.observe(root, { attributes: true, attributeFilter: ['data-impeccable-secret-field', 'data-impeccable-secret-maybe', 'type', 'autocomplete'], attributeOldValue: false, subtree: true });
      observers.push({ mo: moMark, kind: 'light-marker' });
      // Continuously observe light/open roots until `verifyClosedGuardInExtWorld` confirms `armTreeGuardInWorld` handoff (Round 25 P1-1).
      const moPre = new MutationObserver(onPreReaderMutation);
      moPre.observe(root, { attributes: true, attributeOldValue: false, characterData: true, childList: true, subtree: true });
      observers.push({ mo: moPre, kind: 'pre-reader' });
    };
    const checkSubtreeForClosed = (startNode) => {
      if (!startNode || state.overflow || state.tainted) return;
      const stack = [startNode];
      while (stack.length && !state.overflow && !state.tainted) {
        const cur = stack.pop();
        if (!cur || cur.nodeType !== 1) continue;
        if (++state.budget > maxNodes) { state.overflow = true; return; }
        if (isMarked(cur) || state.lightMarked.has(cur)) { state.tainted = true; return; }
        if (cur.shadowRoot) {
          // Any added or removed subtree containing an unobserved open shadow root lacks continuous history (Round 5 P1-1).
          if (!state.observedOpen.has(cur.shadowRoot)) { state.tainted = true; return; }
          for (let c = cur.shadowRoot.firstElementChild; c; c = c.nextElementSibling) stack.push(c);
        } else {
          const closed = openClosed(cur);
          if (closed === 'error' || closed) { state.tainted = true; return; }
        }
        for (let c = cur.firstElementChild; c; c = c.nextElementSibling) stack.push(c);
      }
    };
    function onHostChange(records) {
      for (const rec of records) {
        if (state.overflow || state.tainted) return;
        if (isInLightMarked(rec.target)) { state.tainted = true; return; }
        for (const added of rec.addedNodes) if (added?.nodeType === 1) checkSubtreeForClosed(added);
        for (const removed of rec.removedNodes) if (removed?.nodeType === 1) checkSubtreeForClosed(removed);
      }
    }
    state.onHostChange = onHostChange;
    observeStructure(document);
    const allFields = [];
    const closedHosts = [];
    const closedSlots = [];
    let closedEnqueued = 0;
    const stack = [];
    for (let c = document.firstElementChild; c; c = c.nextElementSibling) {
      if (++closedEnqueued > maxNodes || ((closedEnqueued & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; break; }
      stack.push([c, false, false]);
    }
    while (stack.length && !state.overflow) {
      const [el, closedNow, markedNow] = stack.pop();
      if (++state.budget > maxNodes || ((state.budget & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; break; }
      const ownMarked = isMarked(el);
      const nextMarked = markedNow || ownMarked;
      if (closedNow && nextMarked) state.tainted = true;
      else if (!closedNow && ownMarked) state.lightMarked.add(el);
      else if (!nextMarked) {
        if (el.tagName === 'LABEL') {
          const forAttr = readAttr(el, 'for');
          if (forAttr.overflow) { state.overflow = true; break; }
          if (forAttr.value) {
            const rn = el.getRootNode?.() ?? document;
            let rootFor = state.forLabels.get(rn);
            if (!rootFor) { rootFor = new Map(); state.forLabels.set(rn, rootFor); }
            let lblSet = rootFor.get(forAttr.value);
            if (!lblSet) { lblSet = new Set(); rootFor.set(forAttr.value, lblSet); }
            lblSet.add(el);
          }
        }
        if (closedNow && el.tagName === 'SLOT') closedSlots.push(el);
        if (isField(el) || el.tagName?.includes('-') || el.hasAttribute?.('is')) {
          allFields.push(el);
          if (closedNow) state.closedFields.push(el);
        }
      }
      if (el.shadowRoot) {
        if (closedNow) {
          state.hadOpenInClosed.add(el);
          observeClosed(el.shadowRoot);
        } else {
          observeStructure(el.shadowRoot);
        }
        for (let c = el.shadowRoot.firstElementChild; c; c = c.nextElementSibling) {
          if (++closedEnqueued > maxNodes || ((closedEnqueued & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; break; }
          stack.push([c, closedNow, nextMarked]);
        }
      } else {
        const closed = openClosed(el);
        if (closed === 'error') { state.tainted = true; break; }
        if (closed) {
          state.hasClosedRoots = true;
          if (nextMarked) state.tainted = true;
          state.hadClosed.add(el);
          closedHosts.push(el);
          const hostRoot = el.getRootNode?.();
          if (hostRoot && (hostRoot === document || hostRoot.nodeType === 11)) observeLabelRoot(hostRoot);
          observeClosed(closed);
          for (let c = closed.firstElementChild; c; c = c.nextElementSibling) {
            if (++closedEnqueued > maxNodes || ((closedEnqueued & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; break; }
            stack.push([c, true, nextMarked]);
          }
        }
      }
      for (let c = el.firstElementChild; c; c = c.nextElementSibling) {
        if (++closedEnqueued > maxNodes || ((closedEnqueued & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; break; }
        stack.push([c, closedNow, nextMarked]);
      }
    }
    // Build one bounded, transitive label/description dependency graph for ALL controls in the initial synchronous scan so both `pre-reader` ARIA text/attribute observation (Round 26 P1-1) and closed-root label participation (Round 9 P2-3, Round 18 P1-1, Round 25 P2-4) share complete coverage.
    if (!state.overflow && !state.tainted && (allFields.length > 0 || closedHosts.length > 0)) {
      if (closedHosts.length > 0) {
        for (const hostEl of closedHosts) {
          let anc = hostEl;
          let hops = 0;
          while (anc && ++hops <= 200) {
            if (anc.nodeType === 1) {
              state.closedHostAncestors.add(anc);
              const ancId = anc.getAttribute?.('id');
              if (typeof ancId === 'string' && ancId) state.closedHostAncestorIds.add(ancId);
            }
            anc = composedParent(anc);
          }
          if (hops > 200) { state.tainted = true; break; }
        }
      }
      if (!state.tainted) {
        if (closedHosts.length > 0) {
          observeLabelRoot(document);
          for (const openRoot of state.observedOpen) observeLabelRoot(openRoot);
        } else {
          collectClosedContentRules(document);
          for (const openRoot of state.observedOpen) collectClosedContentRules(openRoot);
        }
        const closedFieldSet = new Set(state.closedFields);
        const enqueueAriaRefs = (node, into, seenSet, attrs = ['aria-labelledby', 'aria-describedby'], props = ['ariaLabelledByElements', 'ariaDescribedByElements']) => {
          const rn = node.getRootNode?.() ?? document;
          for (const attr of attrs) {
            const raw = node.getAttribute?.(attr);
            if (raw == null) continue;
            const str = String(raw);
            if (str.length > ATTR_MAX) { state.tainted = true; return; }
            const ids = str.split(/\s+/).filter(Boolean);
            if (ids.length > 64) { state.tainted = true; return; }
            for (const id of ids) {
              const refEl = typeof rn.getElementById === 'function' ? rn.getElementById(id) : null;
              if (refEl && refEl.nodeType === 1 && !seenSet.has(refEl)) into.push(refEl);
            }
          }
          for (const prop of props) {
            const list = node?.[prop];
            if (list && typeof list.length === 'number') {
              if (list.length > 64) { state.tainted = true; return; }
              for (let i = 0; i < list.length; i++) {
                const refEl = list[i];
                if (refEl && refEl.nodeType === 1 && !seenSet.has(refEl)) into.push(refEl);
              }
            }
          }
        };
        const targetUses = new Map();
        const markTargetUse = (target, kind) => {
          if (!target) return;
          const prev = targetUses.get(target);
          // 'primary' overrides 'ordinary-desc' so a target shared with a non-ordinary field or used as a primary label always gets the broad matcher (Round 25 P2-4).
          if (prev !== 'primary') targetUses.set(target, kind);
        };
        // Bounded, marker-aware traversal for classifying an open field's own primary label without ever calling unbounded `textContent` or reading marked descendants / nested controls (Round 26 P2-2).
        const readSafeOrdinaryOpenText = (seed, subjectField) => {
          if (!seed || seed.nodeType !== 1) return null;
          if (isMarked(seed) || isInLightMarked(seed)) return null;
          if (state.observedClosed.has(seed.getRootNode?.()) || state.closedHostAncestors.has(seed)) return null;
          let totalChars = 0;
          let buf = '';
          const seen = new Set();
          let enq = state.budget;
          const tStack = [seed];
          while (tStack.length) {
            const cur = tStack.pop();
            if (!cur || seen.has(cur)) continue;
            seen.add(cur);
            if (++state.budget > maxNodes || ((state.budget & 63) === 0 && Date.now() > state.phaseDeadlineAt)) { state.overflow = true; return null; }
            if (cur.nodeType === 3) {
              const len = typeof cur.length === 'number' ? cur.length : String(cur.nodeValue ?? '').length;
              if (totalChars + len > LABEL_TEXT_MAX) return null;
              const piece = typeof cur.substringData === 'function' ? cur.substringData(0, len) : String(cur.nodeValue ?? '');
              if (piece) {
                totalChars += len;
                buf += buf && !/\s$/.test(buf) && !/^\s/.test(piece) ? ` ${piece}` : piece;
              }
            } else if (cur.nodeType === 1) {
              if (isMarked(cur) || state.lightMarked.has(cur)) return null;
              if (cur === subjectField || isHiddenInput(cur)) continue;
              if (isValueBearingControl(cur)) return null;
              if (state.observedClosed.has(cur.getRootNode?.()) || state.closedHostAncestors.has(cur)) return null;
              const sr = cur.shadowRoot;
              const kids = sr?.childNodes ?? cur.childNodes;
              if (kids && kids.length > 0) {
                if (kids.length > maxNodes - enq) { state.overflow = true; return null; }
                for (let i = kids.length - 1; i >= 0; i--) {
                  if (++enq > maxNodes) { state.overflow = true; return null; }
                  tStack.push(kids[i]);
                }
              }
            }
          }
          return buf.trim();
        };
        const isOrdinaryOpenField = (f, openPrimarySeeds, allowPersonName = true) => {
          // Short-circuit explicit secrets (markers, password inputs, secret autocomplete tokens) BEFORE reading names or label text (Round 30 P2-3).
          if (isMarked(f) || isInLightMarked(f)) return false;
          if (f.tagName === 'INPUT' && getShort(f, 'type') === 'password') return false;
          const ac = readAttr(f, 'autocomplete');
          if (ac.overflow) return false;
          if (ac.value) {
            const acToks = ac.value.toLowerCase().split(/\s+/);
            if (acToks.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return false;
          }
          let ordinary = false;
          let ordinaryAddress = false;
          let broadCardIdent = false;
          for (const k of ['name', 'id', 'placeholder', 'aria-label']) {
            const a = readAttr(f, k);
            if (a.overflow) return false;
            if (a.value) {
              if (k === 'name' || k === 'id') {
                if (matchesBoundedText(a.value, strongDescRe)) return false;
                if (matchesBoundedText(a.value, re)) broadCardIdent = true;
              } else if (isPrimaryTextSecret(a.value)) {
                return false;
              }
              if (k !== 'id' && a.value.length <= 200) {
                const nv = norm(a.value);
                const passiveOrd = isPassiveCardOrdinaryNorm(nv);
                if (isOrdinaryNorm(nv, allowPersonName) || passiveOrd) ordinary = true;
                if (isOrdinaryNorm(nv, false) || passiveOrd) ordinaryAddress = true;
              }
            }
          }
          if (!ordinary || (broadCardIdent && !ordinaryAddress)) {
            for (const p of openPrimarySeeds) {
              const txt = readSafeOrdinaryOpenText(p, f);
              if (txt && !isPrimaryTextSecret(txt) && txt.length <= 200) {
                const nv = norm(txt);
                const passiveOrd = isPassiveCardOrdinaryNorm(nv);
                if (isOrdinaryNorm(nv, allowPersonName) || passiveOrd) ordinary = true;
                if (isOrdinaryNorm(nv, false) || passiveOrd) ordinaryAddress = true;
              }
            }
          }
          if (broadCardIdent && !ordinaryAddress) return false;
          return ordinary;
        };
        const recordPreReaderAncestors = (node) => {
          let anc = node;
          let hops = 0;
          while (anc && ++hops <= 200) {
            if (anc.nodeType === 1) state.preReaderLabelAncestors.add(anc);
            anc = composedParent(anc);
          }
          if (hops > 200) state.tainted = true;
        };
        const emptySet = new Set();
        for (const f of allFields) {
          if (state.tainted || state.overflow) break;
          if (closedFieldSet.has(f)) continue;
          if (isMarked(f) || isInLightMarked(f)) continue;
          state.hasOpenFields = true;
          recordPreReaderAncestors(f);
          if (state.tainted) break;
          const primarySeeds = [];
          const descSeeds = [];
          const groupSeeds = [];
          enqueueAriaRefs(f, primarySeeds, emptySet, ['aria-labelledby'], ['ariaLabelledByElements']);
          enqueueAriaRefs(f, descSeeds, emptySet, ['aria-describedby'], ['ariaDescribedByElements']);
          if (state.tainted) break;
          if (f.labels) {
            if (f.labels.length > 64) { state.tainted = true; break; }
            for (let i = 0; i < f.labels.length; i++) if (f.labels[i]?.nodeType === 1) primarySeeds.push(f.labels[i]);
          }
          const fId = readAttr(f, 'id');
          if (fId.overflow) { state.tainted = true; break; }
          if (fId.value) {
            const fRoot = f.getRootNode?.() ?? document;
            const matching = state.forLabels.get(fRoot)?.get(fId.value);
            if (matching) {
              if (matching.size > 64) { state.tainted = true; break; }
              for (const lbl of matching) primarySeeds.push(lbl);
            }
          }
          let anc = composedParent(f);
          let hops = 0;
          while (anc && ++hops <= 100) {
            if (anc.nodeType === 11 && state.observedClosed.has(anc) && anc.slotAssignment === 'manual') { state.tainted = true; break; }
            if (anc.nodeType === 1) {
              if (anc.tagName === 'LABEL') primarySeeds.push(anc);
              const isFs = anc.tagName === 'FIELDSET';
              const rToks = isFs ? [] : roleTokens(anc);
              if (rToks === null) { state.tainted = true; break; }
              if (isFs || (Array.isArray(rToks) && (rToks.includes('group') || rToks.includes('radiogroup')))) {
                enqueueAriaRefs(anc, groupSeeds, emptySet, ['aria-labelledby'], ['ariaLabelledByElements']);
                if (state.tainted) break;
                if (isFs) {
                  let fsKids = 0;
                  for (let c = anc.firstElementChild; c; c = c.nextElementSibling) {
                    if (++fsKids > 512) { state.tainted = true; break; }
                    if (c.tagName === 'LEGEND') groupSeeds.push(c);
                  }
                  if (state.tainted) break;
                }
              }
            }
            anc = composedParent(anc);
          }
          if (hops > 100) { state.tainted = true; break; }
          const ordDescField = closedHosts.length > 0 && descSeeds.length > 0 ? isOrdinaryOpenField(f, primarySeeds, true) : false;
          const ordGroupField = closedHosts.length > 0 && groupSeeds.length > 0 ? isOrdinaryOpenField(f, primarySeeds, false) : false;
          for (const s of primarySeeds) markTargetUse(s, 'primary');
          for (const s of descSeeds) markTargetUse(s, ordDescField ? 'ordinary-desc' : 'primary');
          for (const s of groupSeeds) markTargetUse(s, ordGroupField ? 'ordinary-desc' : 'primary');
        }
        // Account for light-DOM controls slotted into a closed shadow root surrounded by a `<fieldset>` / `role="group"` / `<label>` inside that closed shadow root (Round 43 P1-1).
        for (const slotEl of closedSlots) {
          if (state.tainted || state.overflow) break;
          const assigned = typeof slotEl.assignedNodes === 'function' ? slotEl.assignedNodes({ flatten: true }) : [];
          if (!assigned || assigned.length === 0) continue;
          let anc = composedParent(slotEl);
          let hops = 0;
          while (anc && ++hops <= 100) {
            if (anc.nodeType === 11 && anc.slotAssignment === 'manual') { state.tainted = true; break; }
            if (anc.nodeType === 1) {
              if (anc.tagName === 'LABEL') markTargetUse(anc, 'primary');
              const isFs = anc.tagName === 'FIELDSET';
              const rToks = isFs ? [] : roleTokens(anc);
              if (rToks === null) { state.tainted = true; break; }
              if (isFs || (Array.isArray(rToks) && (rToks.includes('group') || rToks.includes('radiogroup')))) {
                if (!hasObservableCustomGroupName(anc)) { state.tainted = true; break; }
                const ga = readAttr(anc, 'aria-label');
                if (ga.overflow || (ga.value && matchesBoundedText(ga.value, re))) { state.tainted = true; break; }
                const slotGrpSeeds = [];
                enqueueAriaRefs(anc, slotGrpSeeds, emptySet, ['aria-labelledby'], ['ariaLabelledByElements']);
                if (state.tainted) break;
                if (isFs) {
                  let fsKids = 0;
                  for (let c = anc.firstElementChild; c; c = c.nextElementSibling) {
                    if (++fsKids > 512) { state.tainted = true; break; }
                    if (c.tagName === 'LEGEND') slotGrpSeeds.push(c);
                  }
                  if (state.tainted) break;
                }
                for (const s of slotGrpSeeds) markTargetUse(s, 'primary');
              }
            }
            anc = composedParent(anc);
          }
          if (hops > 100) { state.tainted = true; break; }
        }
        // Walk each top-level label target once to record `preReaderLabelNodes`/`preReaderLabelAncestors` for ALL open controls AND detect closed-root participation (Round 18 P1-1, P2-5, Round 25 P2-4, Round 26 P1-1).
        let totalDepVisits = 0;
        for (const [topTarget, useKind] of targetUses) {
          if (state.overflow || state.tainted) break;
          recordPreReaderAncestors(topTarget);
          if (state.tainted) break;
          const depQueue = [topTarget];
          const depVisited = new Set();
          let reachesClosed = false;
          while (depQueue.length && !state.overflow && !state.tainted) {
            const cur = depQueue.pop();
            if (!cur || cur.nodeType !== 1 || depVisited.has(cur)) continue;
            depVisited.add(cur);
            state.preReaderLabelNodes.add(cur);
            if (++totalDepVisits > 4_096 || ++state.budget > maxNodes) { state.overflow = true; break; }
            const curRoot = cur.getRootNode?.();
            if (closedHosts.length > 0 && (state.observedClosed.has(curRoot) || state.closedHostAncestors.has(cur) || (cur.parentNode && state.hadClosed.has(cur.parentNode)))) {
              reachesClosed = true;
            }
            enqueueAriaRefs(cur, depQueue, depVisited);
            if (state.tainted) break;
            if (cur.tagName === 'SLOT' && typeof cur.assignedNodes === 'function') {
              const assigned = cur.assignedNodes({ flatten: true });
              if (assigned.length > 4_096 - totalDepVisits) { state.overflow = true; break; }
              for (let i = 0; i < assigned.length; i++) if (assigned[i]?.nodeType === 1 && !depVisited.has(assigned[i])) {
                if (depQueue.length + totalDepVisits > 4_096) { state.overflow = true; break; }
                depQueue.push(assigned[i]);
              }
              if (state.overflow) break;
            }
            const subOpen = cur.shadowRoot;
            const subClosed = (!subOpen && closedHosts.length > 0) ? openClosed(cur) : null;
            if (subClosed === 'error') { state.tainted = true; break; }
            if (subClosed) {
              reachesClosed = true;
            } else if (subOpen) {
              for (let c = subOpen.firstElementChild; c; c = c.nextElementSibling) {
                if (depQueue.length + totalDepVisits > 4_096) { state.overflow = true; break; }
                if (!isValueBearingControl(c) && !depVisited.has(c)) depQueue.push(c);
              }
              if (state.overflow) break;
            }
            for (let c = cur.firstElementChild; c; c = c.nextElementSibling) {
              if (depQueue.length + totalDepVisits > 4_096) { state.overflow = true; break; }
              if (!isValueBearingControl(c) && !depVisited.has(c)) depQueue.push(c);
            }
          }
          if (closedHosts.length > 0 && reachesClosed) {
            state.closedLabelTargets.add(topTarget);
            if (useKind === 'ordinary-desc') state.closedOrdinaryDescTargets.add(topTarget);
            else state.closedPrimaryTargets.add(topTarget);
            let anc = topTarget;
            let hops = 0;
            while (anc && ++hops <= 200) {
              if (anc.nodeType === 1) state.closedLabelAncestors.add(anc);
              anc = composedParent(anc);
            }
            if (hops > 200) { state.tainted = true; break; }
          }
        }
      }
    }
    // Classify fields inside closed roots (and closed roots participating in labels) while continuously observing all external dependencies (Round 6 P1-2, Round 8 P1-1, P1-2).
    if (!state.overflow && !state.tainted) {
      for (const el of state.closedFields) {
        if (state.overflow || state.tainted) break;
        if (isSecretClosedField(el, true)) state.tainted = true;
      }
    }
    // Single shared closed-target classification helper used identically by arm & finish phases (Round 32 P2-2).
    const checkClosedTargets = (trackDeps) => {
      for (const target of state.closedPrimaryTargets) {
        if (state.overflow || state.tainted) return;
        if (readClosedLabelTargets([target], true, trackDeps, null, re, null, true)) state.tainted = true;
      }
      for (const target of state.closedOrdinaryDescTargets) {
        if (state.overflow || state.tainted) return;
        if (state.closedPrimaryTargets.has(target)) continue;
        if (readClosedLabelTargets([target], true, trackDeps, null, strongDescRe, null, false)) state.tainted = true;
      }
    };
    state.checkClosedTargets = checkClosedTargets;
    if (!state.overflow && !state.tainted && (state.closedPrimaryTargets.size > 0 || state.closedOrdinaryDescTargets.size > 0)) {
      checkClosedTargets(true);
    }
    // Inspect active Web Animations touching `content`, `--*`, or `::before`/`::after` on closed roots or open label roots without CDP Animation commands (Round 17 P1-1).
    const ANIM_META_KEYS = new Set(['offset', 'computedOffset', 'easing', 'composite']);
    const hasContentAffectingAnim = () => {
      if (state.closedFields.length === 0 && state.closedLabelTargets.size === 0) return false;
      const roots = new Set([...state.observedClosed, ...state.observedLabelRoots]);
      for (const root of roots) {
        if (typeof root?.getAnimations !== 'function') continue;
        let anims;
        try { anims = root.getAnimations(); } catch { return true; }
        for (const anim of anims ?? []) {
          if (!anim || anim.playState === 'idle') continue;
          const eff = anim.effect;
          if (!eff || eff.pseudoElement === '::before' || eff.pseudoElement === '::after' || eff.pseudoElement === '::marker') return true;
          try {
            const kfs = eff.getKeyframes?.();
            if (!Array.isArray(kfs) || kfs.length === 0) return true;
            let hasStd = false;
            for (const kf of kfs) {
              if (!kf || typeof kf !== 'object') continue;
              for (const k of Object.keys(kf)) {
                if (ANIM_META_KEYS.has(k)) continue;
                if (k === 'content' || k === 'display' || k === 'visibility' || k === 'contentVisibility' || k === 'all' || k.startsWith('--')) return true;
                hasStd = true;
              }
            }
            if (!hasStd) return true;
          } catch { return true; }
        }
      }
      return false;
    };
    state.hasContentAffectingAnim = hasContentAffectingAnim;
    if (!state.overflow && !state.tainted && hasContentAffectingAnim()) state.tainted = true;
    if (state.overflow) { disconnectAll(); return { ok: false, token, docToken, excluded: false, closedTainted: true, hasClosedRoots: state.hasClosedRoots }; }
    if (typeof setTimeout === 'function') {
      state.timer = setTimeout(() => { cleanupState(state); guards.delete(token); }, ttlMs);
    }
    guards.set(token, state);
    return { ok: true, token, docToken, excluded: false, closedTainted: state.tainted, hasClosedRoots: state.hasClosedRoots };
  } catch {
    disconnectAll();
    return { ok: false, token, docToken: null, excluded: false, closedTainted: true, hasClosedRoots: false };
  }
}

/** Paired post-snapshot closed-shadow-root drain & check (P1-1, P1-4, P1-5, P2-4, P2-6, Round 8 P1-1, P1-2). */
function finishClosedRootGuard(token, maxNodes) {
  const KEY = '__impeccableClosedGuards';
  const guards = globalThis[KEY];
  const state = (guards instanceof Map) ? guards.get(token) : null;
  if (guards instanceof Map) guards.delete(token);
  if (!state || state.token !== token) return { ok: false, token, docToken: null, excluded: false, closedTainted: true, hasClosedRoots: false };
  if (state.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(state.timer); } catch {} }
  if (state.excluded) return { ok: true, token, docToken: state.docToken, excluded: true, closedTainted: false, hasClosedRoots: false };
  const disconnectAll = () => {
    for (const entry of state.observers ?? []) { try { entry.mo.disconnect(); } catch {} }
    for (const l of state.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
  };
  try {
    const getClosed = globalThis.chrome?.dom?.openOrClosedShadowRoot;
    if (typeof getClosed !== 'function') { disconnectAll(); return { ok: false, token, docToken: state.docToken, excluded: false, closedTainted: true, hasClosedRoots: state.hasClosedRoots }; }
    for (const entry of state.observers) {
      const recs = entry.mo.takeRecords();
      if (recs.length) {
        if (entry.kind === 'structure') state.onHostChange(recs);
        else if (entry.kind === 'light-marker') state.onLightMarkerChange(recs);
        else if (entry.kind === 'pre-reader') state.onPreReaderMutation?.(recs);
        else if (entry.kind === 'label') state.onLabelDepMutation(recs);
        else if (typeof state.onClosedMutation === 'function') state.onClosedMutation(recs);
        else state.tainted = true;
      }
      entry.mo.disconnect();
    }
    for (const l of state.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
    const html = 'http://www.w3.org/1999/xhtml';
    const isMarked = (el) => el?.nodeType === 1 && (el.hasAttribute('data-impeccable-secret-field') || el.hasAttribute('data-impeccable-secret-maybe'));
    const openClosed = (el) => {
      if (el.nodeType !== 1 || el.shadowRoot || (el.namespaceURI && el.namespaceURI !== html)) return null;
      try { return getClosed.call(globalThis.chrome.dom, el) ?? null; } catch { return 'error'; }
    };
    const finDeadlineAt = Date.now() + 1_500;
    state.phaseDeadlineAt = finDeadlineAt;
    state.closedCssMatchCount = 0;
    state.closedGenCache = new Map();
    let finEnqueued = 0;
    const stack = [];
    for (let c = document.firstElementChild; c; c = c.nextElementSibling) {
      if (++finEnqueued > maxNodes || ((finEnqueued & 63) === 0 && Date.now() > finDeadlineAt)) { state.overflow = true; break; }
      stack.push([c, false, false]);
    }
    while (stack.length && !state.overflow && !state.tainted) {
      const [el, closedNow, markedNow] = stack.pop();
      if (++state.budget > maxNodes || ((state.budget & 63) === 0 && Date.now() > finDeadlineAt)) { state.overflow = true; break; }
      const nextMarked = markedNow || isMarked(el);
      if (closedNow && nextMarked) { state.tainted = true; break; }
      if (el.shadowRoot) {
        if (closedNow ? !state.hadOpenInClosed.has(el) : !state.observedOpen.has(el.shadowRoot)) { state.tainted = true; break; }
        for (let c = el.shadowRoot.firstElementChild; c; c = c.nextElementSibling) {
          if (++finEnqueued > maxNodes || ((finEnqueued & 63) === 0 && Date.now() > finDeadlineAt)) { state.overflow = true; break; }
          stack.push([c, closedNow, nextMarked]);
        }
      } else {
        const closed = openClosed(el);
        if (closed === 'error') { state.tainted = true; break; }
        if (closed) {
          state.hasClosedRoots = true;
          if (nextMarked || !state.hadClosed.has(el)) { state.tainted = true; break; }
          for (let c = closed.firstElementChild; c; c = c.nextElementSibling) {
            if (++finEnqueued > maxNodes || ((finEnqueued & 63) === 0 && Date.now() > finDeadlineAt)) { state.overflow = true; break; }
            stack.push([c, true, nextMarked]);
          }
        }
      }
      for (let c = el.firstElementChild; c; c = c.nextElementSibling) {
        if (++finEnqueued > maxNodes || ((finEnqueued & 63) === 0 && Date.now() > finDeadlineAt)) { state.overflow = true; break; }
        stack.push([c, closedNow, nextMarked]);
      }
    }
    if (!state.overflow && !state.tainted && state.lightMarked instanceof Set) {
      for (const el of state.lightMarked) {
        if (!el || el.isConnected === false || !isMarked(el)) { state.tainted = true; break; }
      }
    }
    if (!state.overflow && !state.tainted && typeof state.isSecretClosedField === 'function') {
      for (const el of state.closedFields ?? []) {
        if (state.overflow || state.tainted) break;
        if (state.isSecretClosedField(el, false)) state.tainted = true;
      }
    }
    if (!state.overflow && !state.tainted) {
      if (typeof state.checkClosedTargets === 'function') {
        state.checkClosedTargets(false);
      } else if (typeof state.readClosedLabelTargets === 'function') {
        for (const target of state.closedPrimaryTargets ?? []) {
          if (state.overflow || state.tainted) break;
          if (state.readClosedLabelTargets([target], true, false, null, state.re, null, true)) state.tainted = true;
        }
        for (const target of state.closedOrdinaryDescTargets ?? []) {
          if (state.overflow || state.tainted) break;
          if (state.closedPrimaryTargets?.has(target)) continue;
          if (state.readClosedLabelTargets([target], true, false, null, state.strongDescRe, null, false)) state.tainted = true;
        }
      }
    }
    if (!state.overflow && !state.tainted && typeof state.hasContentAffectingAnim === 'function' && state.hasContentAffectingAnim()) {
      state.tainted = true;
    }
    return { ok: !state.overflow, token, docToken: state.docToken, excluded: false, closedTainted: state.tainted || state.overflow, hasClosedRoots: state.hasClosedRoots };
  } catch {
    disconnectAll();
    return { ok: false, token, docToken: state.docToken, excluded: false, closedTainted: true, hasClosedRoots: state.hasClosedRoots };
  }
}

/** Idempotent cleanup invoked if `finishClosedRootGuard` fails to drain a frame's closed-root guard (P2-7, P2-9). */
function cancelClosedRootGuard(token) {
  const guards = globalThis.__impeccableClosedGuards;
  if (!(guards instanceof Map)) return;
  const state = guards.get(token);
  guards.delete(token);
  if (!state) return;
  if (state.timer != null && typeof clearTimeout === 'function') { try { clearTimeout(state.timer); } catch {} }
  for (const entry of state.observers ?? []) { try { entry.mo.disconnect(); } catch {} }
  for (const l of state.listeners ?? []) { try { l.target.removeEventListener(l.type ?? 'slotchange', l.fn, true); } catch {} }
}

/** Zero-DOM-work tagger used only when multiple sibling frames share the same parent + URL (Round 8 P2-5). */
function probeFrameBind(bindToken) {
  const id = `${bindToken}:${Math.random().toString(36).slice(2, 10)}`;
  globalThis.__impeccableFrameBind = { bindToken, id };
  return id;
}

/** Reads and clears the tag planted by `probeFrameBind` inside a specific CDP frame's extension world (Round 8 P2-5). */
function readFrameBind(bindToken) {
  try {
    const b = globalThis.__impeccableFrameBind;
    if (!b || b.bindToken !== bindToken) return null;
    delete globalThis.__impeccableFrameBind;
    return typeof b.id === 'string' ? b.id : null;
  } catch {
    return null;
  }
}

/**
 * Evaluates in the extension's own `ISOLATED` world for a specific CDP `frameId` to prove that exact
 * document holds an active, non-excluded, untainted closed-root guard for `closedToken` and still matches
 * `homeOrigin` (Round 7 P1-2). Page scripts cannot access or forge `globalThis.__impeccableClosedGuards`.
 */
function verifyClosedGuardInExtWorld(closedToken, homeOrigin) {
  try {
    const guards = globalThis.__impeccableClosedGuards;
    const st = (guards instanceof Map) ? guards.get(closedToken) : null;
    if (!st || st.token !== closedToken || st.excluded || typeof st.docToken !== 'string' || !st.docToken) {
      return null;
    }
    // Drain and hand off `pre-reader` observers synchronously AFTER the reader tree guard is armed so `[t0, t1+]` overlaps `[t1, seal]` with zero unobserved interval across light DOM, open shadow DOM, and closed shadow DOM (Round 25 P1-1).
    if (Array.isArray(st.observers)) {
      const keep = [];
      for (const entry of st.observers) {
        if (entry?.kind === 'pre-reader') {
          const recs = entry.mo.takeRecords();
          if (recs.length) st.onPreReaderMutation?.(recs);
          try { entry.mo.disconnect(); } catch {}
        } else {
          keep.push(entry);
        }
      }
      st.observers = keep;
    }
    if (st.tainted || st.overflow) return null;
    const href = String(globalThis.location?.href ?? '');
    const origin = String(globalThis.location?.origin ?? '');
    const sameOrigin = !href || href === 'about:blank' || href === 'about:srcdoc' || (homeOrigin !== null && origin === homeOrigin);
    if (!sameOrigin) return null;
    return { ok: true, docToken: st.docToken };
  } catch {
    return null;
  }
}

/**
 * Drain snapshot-window mutations and resolve membership for `rawNodes` via top-down AX tree pruning + batched
 * in-world integer checks (`classifyFlaggedBatchInWorld`) using `DOM.resolveNode` + `objectGroup` cleanup.
 * Never rereads AX payloads (`getPartialAXTree`) or DOM attributes (`describeNode`), prunes clean subtrees
 * (`0`) in O(flagged depth) on large pages, and withholds unverified frontier branches if the check budget is
 * exceeded while preserving explicitly verified clean branches (Round 16 P2-5, Round 17 P2-4, P2-5).
 */
async function resolveGuardResult(contextId, token, rawNodes, deadlineAt) {
  const emptyFail = { flaggedIds: new Set(), taintedOnlyIds: new Set(), enclosingSourceIds: new Set(), failed: true, rootTitleSecret: true, sealed: false };
  if (Date.now() > deadlineAt || !Array.isArray(rawNodes) || rawNodes.length > AX_NODES_MAX) return emptyFail;
  const res = await withTimeout(cmd('Runtime.evaluate', {
    expression: `(${finishTreeGuardInWorld})(${JSON.stringify(token)}, ${GUARD_FLAGGED_MAX})`,
    contextId,
    returnByValue: true,
  }), deadlineAt - Date.now(), null);
  const val = res && !res.exceptionDetails ? res.result?.value : null;
  if (!val || typeof val !== 'object' || val.token !== token) {
    return emptyFail;
  }
  const rootTitleSecret = val.rootTitleSecret === true;
  if (val.status === 'empty') return { flaggedIds: new Set(), taintedOnlyIds: new Set(), enclosingSourceIds: new Set(), failed: false, rootTitleSecret, sealed: false };
  if (val.status !== 'check') return { flaggedIds: new Set(), taintedOnlyIds: new Set(), enclosingSourceIds: new Set(), failed: true, rootTitleSecret: true, sealed: val.status === 'failed' && val.keptArmed !== true, invalidated: val.invalidated === true, retryable: val.retryable === true, keptArmed: val.keptArmed === true };
  const ids = new Set();
  const taintedOnlyIds = new Set();
  const enclosingSourceIds = new Set();
  const checkedBackend = new Map();
  const objectGroup = `impeccable-guard-${token}`;
  let groupDispatched = false;
  let groupReleased = false;
  let failed = false;
  let budgetExhausted = false;
  const nodesList = rawNodes;
  const byId = new Map();
  const byBackend = new Map();
  const relatedTargets = new Set();
  const ownedBackends = new Set();
  const refBudget = { edges: 0, maxEdges: AX_REF_EDGES_MAX, exceeded: false };
  for (let i = 0; i < nodesList.length; i++) {
    if ((i & 511) === 0 && Date.now() > deadlineAt) return emptyFail;
    const n = nodesList[i];
    byId.set(n.nodeId, n);
    if (Number.isInteger(n.backendDOMNodeId)) {
      let bucket = byBackend.get(n.backendDOMNodeId);
      if (!bucket) { bucket = []; byBackend.set(n.backendDOMNodeId, bucket); }
      bucket.push(n);
    }
    const refs = collectAxNodeRefs(n, refBudget);
    if (refBudget.exceeded) return emptyFail;
    for (const refId of refs) relatedTargets.add(refId);
    for (const p of n.properties ?? []) {
      if (p?.name === 'owns') {
        collectAxValueRefs(p.value, ownedBackends, 0, refBudget);
        if (refBudget.exceeded) return emptyFail;
      }
    }
  }
  // Classify a batch of unique backendNodeIds in ONE `Runtime.callFunctionOn` call using an explicit `objectGroup` (Round 17 P2-4, P2-5).
  const classifyBatch = async (backendIds) => {
    const unique = [];
    const seen = new Set();
    for (const bid of backendIds) {
      if (!Number.isInteger(bid) || checkedBackend.has(bid) || seen.has(bid)) continue;
      if (checkedBackend.size + unique.length >= GUARD_RAW_NODES_MAX) { budgetExhausted = true; break; }
      seen.add(bid);
      unique.push(bid);
    }
    if (!unique.length) return;
    if (Date.now() > deadlineAt) { failed = true; return; }
    groupDispatched = true;
    const resolved = await Promise.all(unique.map(async (backendNodeId) => {
      let timedOut = false;
      const p = cmd('DOM.resolveNode', { backendNodeId, executionContextId: contextId, objectGroup })
        .then((r) => {
          const lateId = r?.object?.objectId;
          if ((timedOut || groupReleased) && lateId) {
            void cmd('Runtime.releaseObject', { objectId: lateId }).catch(() => undefined);
          }
          return r;
        }, () => null);
      const r = await withTimeout(p, deadlineAt - Date.now(), null, () => { timedOut = true; });
      return { backendNodeId, objectId: r?.object?.objectId ?? null };
    }));
    if (resolved.some((r) => !r.objectId)) { failed = true; return; }
    const hit = await withTimeout(cmd('Runtime.callFunctionOn', {
      objectId: resolved[0].objectId,
      functionDeclaration: classifyFlaggedBatchInWorld.toString(),
      arguments: [{ value: token }, ...resolved.slice(1).map((r) => ({ objectId: r.objectId }))],
      returnByValue: true,
    }), deadlineAt - Date.now(), null);
    const codes = hit && !hit.exceptionDetails && Array.isArray(hit.result?.value) ? hit.result.value : null;
    if (!codes || codes.length !== resolved.length) { failed = true; return; }
    for (let i = 0; i < resolved.length; i++) {
      const code = codes[i];
      if (code !== 0 && code !== 1 && code !== 2 && code !== 3) { failed = true; return; }
      const bid = resolved[i].backendNodeId;
      checkedBackend.set(bid, code);
      if (code === 2) ids.add(bid);
      else if (code === 1) taintedOnlyIds.add(bid);
      else if (code === 3) { taintedOnlyIds.add(bid); enclosingSourceIds.add(bid); }
    }
  };
  const withholdNodeBranch = (startNode) => {
    const stack = [startNode];
    const seen = new Set();
    while (stack.length) {
      const cur = stack.pop();
      if (!cur || seen.has(cur.nodeId)) continue;
      seen.add(cur.nodeId);
      if (Number.isInteger(cur.backendDOMNodeId)) {
        ids.add(cur.backendDOMNodeId);
        continue;
      }
      for (const cid of cur.childIds ?? []) {
        const ch = byId.get(cid);
        if (ch) stack.push(ch);
      }
    }
  };
  try {
    // 1. Top-down BFS pruning from AX tree roots AND every AX `owns` target in the captured snapshot (never assuming clean DOM ancestry on an owner proves an AX-owned subtree is clean, Round 19 P1-1).
    const hasParent = new Set();
    for (const n of nodesList) {
      if (n.parentId !== undefined && byId.has(n.parentId)) hasParent.add(n.nodeId);
      for (const cid of n.childIds ?? []) if (byId.has(cid)) hasParent.add(cid);
    }
    const visitedNodes = new Set();
    const expandFrontier = async (initialFrontier) => {
      let frontier = initialFrontier;
      while (frontier.length && !failed && !budgetExhausted) {
        const nextFrontier = [];
        const toExpandNow = [];
        const toClassify = [];
        for (const n of frontier) {
          if (!n || visitedNodes.has(n.nodeId)) continue;
          visitedNodes.add(n.nodeId);
          if (!Number.isInteger(n.backendDOMNodeId) || ROOT_ROLES.has(n.role?.value)) {
            toExpandNow.push(n);
          } else if (checkedBackend.has(n.backendDOMNodeId)) {
            const c = checkedBackend.get(n.backendDOMNodeId);
            if (c === 1 || c === 3) toExpandNow.push(n);
          } else {
            toClassify.push(n);
          }
        }
        for (const n of toExpandNow) {
          for (const cid of n.childIds ?? []) {
            const ch = byId.get(cid);
            if (ch && !visitedNodes.has(ch.nodeId)) nextFrontier.push(ch);
          }
        }
        for (let i = 0; i < toClassify.length && !failed && !budgetExhausted; i += GUARD_RESOLVE_CONCURRENCY) {
          const chunk = toClassify.slice(i, i + GUARD_RESOLVE_CONCURRENCY);
          await classifyBatch(chunk.map((n) => n.backendDOMNodeId));
          if (failed) break;
          for (const n of chunk) {
            const code = checkedBackend.get(n.backendDOMNodeId);
            if (code === undefined) {
              withholdNodeBranch(n);
            } else if (code === 1 || code === 3) {
              for (const cid of n.childIds ?? []) {
                const ch = byId.get(cid);
                if (ch && !visitedNodes.has(ch.nodeId)) nextFrontier.push(ch);
              }
            }
          }
          if (budgetExhausted) {
            for (let j = i + GUARD_RESOLVE_CONCURRENCY; j < toClassify.length; j++) withholdNodeBranch(toClassify[j]);
          }
        }
        if (budgetExhausted) {
          for (const n of nextFrontier) withholdNodeBranch(n);
          break;
        }
        frontier = nextFrontier;
      }
    };
    const initialSeeds = nodesList.filter((n) => !hasParent.has(n.nodeId));
    for (const bid of ownedBackends) {
      for (const ownedNode of byBackend.get(bid) ?? []) initialSeeds.push(ownedNode);
    }
    await expandFrontier(initialSeeds);
    // 2. Check cross-branch `relatedNodes` targets (e.g. `aria-labelledby`/`describedby`/`owns`) AND expand any `1` (`containsFlagged`) AX subtrees reached through them (Round 19 P1-1).
    const uncheckedRefs = Array.from(relatedTargets).filter((id) => !checkedBackend.has(id));
    for (let i = 0; i < uncheckedRefs.length && !failed; i += GUARD_RESOLVE_CONCURRENCY) {
      if (budgetExhausted) {
        for (let j = i; j < uncheckedRefs.length; j++) ids.add(uncheckedRefs[j]);
        break;
      }
      const chunk = uncheckedRefs.slice(i, i + GUARD_RESOLVE_CONCURRENCY);
      await classifyBatch(chunk);
      if (budgetExhausted) {
        for (const bid of chunk) if (!checkedBackend.has(bid)) ids.add(bid);
      }
    }
    if (!failed) {
      const refExpandSeeds = [];
      for (const bid of relatedTargets) {
        const c = checkedBackend.get(bid);
        if (c !== 1 && c !== 3) continue;
        for (const axNode of byBackend.get(bid) ?? []) {
          if (!visitedNodes.has(axNode.nodeId)) refExpandSeeds.push(axNode);
          else {
            for (const cid of axNode.childIds ?? []) {
              const ch = byId.get(cid);
              if (ch && !visitedNodes.has(ch.nodeId)) refExpandSeeds.push(ch);
            }
          }
        }
      }
      if (refExpandSeeds.length) {
        if (budgetExhausted) {
          for (const n of refExpandSeeds) withholdNodeBranch(n);
        } else {
          await expandFrontier(refExpandSeeds);
        }
      }
    }
  } finally {
    groupReleased = true;
    if (groupDispatched) {
      await withTimeout(cmd('Runtime.releaseObjectGroup', { objectGroup }), GUARD_CLEANUP_MS, undefined);
    }
  }
  return { flaggedIds: ids, taintedOnlyIds, enclosingSourceIds, failed, rootTitleSecret, sealed: false };
}

/**
 * A tree without what a secret field or marked secret container holds: it keeps its role and its states alone.
 * Its name, description, value and text-bearing properties go too, as a page may set any of them from the secret
 * (REN-2935), and so does the text inside it. Ancestors and controls whose accessible name/description/value
 * transitively depends on secret or DOM-flagged nodes are scrubbed to a fixed point (P1-1, P1-2). Root metadata
 * (`RootWebArea.name`/`description`) is scrubbed whenever `html`/`head`/`title` is marked or referenced (Round 4 P1-2).
 */
async function withoutSecrets(nodes, { flaggedIds = null, taintedOnlyIds = null, enclosingSourceIds = null, failed = false, rootTitleSecret = false, deadlineAt = null, classifyNode = null } = {}) {
  if (failed) return [];
  const timedOut = () => Boolean(deadlineAt && Date.now() > deadlineAt);
  const failBudget = () => (deadlineAt ? null : []);
  if (!Array.isArray(nodes) || nodes.length > AX_NODES_MAX || timedOut()) return failBudget();
  const editable = (n) => n.properties?.some((p) => p.name === 'editable') && n.properties?.some((p) => p.name === 'focusable' && p.value?.value === true);
  const isFieldNode = (n) => FIELD_ROLES.has(n.role?.value) || editable(n);
  const fields = [];
  const byId = new Map();
  const byBackend = new Map();
  const parentOf = new Map();
  for (let i = 0; i < nodes.length; i++) {
    if ((i & 511) === 0 && timedOut()) return failBudget();
    const n = nodes[i];
    byId.set(n.nodeId, n);
    if (isFieldNode(n)) fields.push(n);
    if (Number.isInteger(n.backendDOMNodeId)) {
      let bucket = byBackend.get(n.backendDOMNodeId);
      if (!bucket) { bucket = []; byBackend.set(n.backendDOMNodeId, bucket); }
      bucket.push(n.nodeId);
    }
    if (n.parentId !== undefined) parentOf.set(n.nodeId, n.parentId);
    for (const c of n.childIds ?? []) parentOf.set(c, n.nodeId);
  }
  const secret = new Set();
  const taintedBackends = new Set();
  const scrubRoot = new Set();
  const scrubMeta = new Set();
  const markBackend = (backendId) => {
    if (Number.isInteger(backendId)) taintedBackends.add(backendId);
    for (const nid of byBackend.get(backendId) ?? []) {
      const node = byId.get(nid);
      if (node && ROOT_ROLES.has(node.role?.value)) scrubRoot.add(nid);
      else secret.add(nid);
    }
  };
  if (flaggedIds?.size) {
    for (const id of flaggedIds) markBackend(id);
  }
  if (taintedOnlyIds?.size) {
    for (const id of taintedOnlyIds) {
      if (Number.isInteger(id)) taintedBackends.add(id);
      // Scrub metadata (name/value/description) on any AX node whose DOM subtree contains a flagged descendant (Round 12 P1-1).
      for (const nid of byBackend.get(id) ?? []) {
        const node = byId.get(nid);
        if (!node || secret.has(nid)) continue;
        if (ROOT_ROLES.has(node.role?.value)) scrubRoot.add(nid);
        else if (isFieldNode(node)) secret.add(nid);
        else scrubMeta.add(nid);
      }
    }
  }
  if (rootTitleSecret) {
    for (const n of nodes) if (ROOT_ROLES.has(n.role?.value)) scrubRoot.add(n.nodeId);
  }
  const drop = new Set();
  const addTaint = (node) => {
    if (Number.isInteger(node?.backendDOMNodeId) && !taintedBackends.has(node.backendDOMNodeId)) {
      taintedBackends.add(node.backendDOMNodeId);
      return true;
    }
    return false;
  };
  const under = (id) => {
    for (const c of byId.get(id)?.childIds ?? []) {
      if (!drop.has(c)) {
        drop.add(c);
        addTaint(byId.get(c));
        under(c);
      }
    }
  };
  // Compute covered descendants of already-flagged secret wrappers BEFORE field classification so covered secret descendants are never inspected, cached, or sent across CDP (Round 20 P2-2).
  for (const id of secret) {
    addTaint(byId.get(id));
    under(id);
  }
  // Classify uncovered fields and ancestors strictly in-world via boolean `{ secret, marked }` results, keying cache by node identity/mode without raw customer text (Round 9 P2-4, Round 20 P2-2).
  const classified = new Map();
  const classifyOnce = (cacheKey, backendNodeId, hasLabel, textLike, hasDesc = false, checkGroup = false) => {
    if (!classified.has(cacheKey)) {
      if (typeof classifyNode !== 'function') {
        classified.set(cacheKey, Promise.resolve(null));
      } else {
        const p = Promise.resolve(classifyNode(backendNodeId, hasLabel, textLike, hasDesc, checkGroup)).catch(() => null);
        classified.set(cacheKey, deadlineAt ? withTimeout(p, deadlineAt - Date.now(), null) : p);
      }
    }
    return classified.get(cacheKey);
  };
  for (let i = 0; i < fields.length; i += GUARD_RESOLVE_CONCURRENCY) {
    const batch = fields.slice(i, i + GUARD_RESOLVE_CONCURRENCY);
    await Promise.all(batch.map(async (n, offset) => {
      if (secret.has(n.nodeId) || drop.has(n.nodeId)) return;
      const idx = i + offset;
      const role = n.role?.value;
      const textLike = TEXT_FIELD_ROLES.has(role) || editable(n);
      const primaryLabel = String(n.name?.value ?? '');
      const nameSources = collectAxSourceList(n.name);
      const primaryDesc = String(n.description?.value ?? '');
      const descSources = collectAxSourceList(n.description);
      const labelTooLong = primaryLabel.length > WORKER_TEXT_MAX;
      const normPrimaryLabel = primaryLabel && !labelTooLong ? normalizeSecretText(primaryLabel) : '';
      const passiveOrdPrimary = Boolean(normPrimaryLabel && isPassiveCardDecoratedOrdinary(normPrimaryLabel, STRONG_SECRET_DESC, isOrdinaryFieldName));
      const nameSecret = Boolean(
        labelTooLong
        || (normPrimaryLabel && SECRET_NAME.test(normPrimaryLabel) && !passiveOrdPrimary)
        || nameSources.some((s) => isPrimarySecretText(s)),
      );
      const ordinaryPrimary = Boolean(normPrimaryLabel && !nameSecret && (isOrdinaryFieldName(normPrimaryLabel, true) || passiveOrdPrimary));
      const ordinaryAddress = Boolean(normPrimaryLabel && !nameSecret && (isOrdinaryFieldName(normPrimaryLabel, false) || passiveOrdPrimary));
      const descRe = ordinaryPrimary ? STRONG_SECRET_DESC : SECRET_NAME;
      const groupRe = ordinaryAddress ? STRONG_SECRET_DESC : SECRET_NAME;
      const descSecret = Boolean(
        (primaryDesc && matchesSecretText(primaryDesc, descRe))
        || descSources.some((s) => matchesSecretText(s, descRe)),
      );
      let groupSecret = false;
      const groupBackends = [];
      if (textLike && !nameSecret && !descSecret) {
        let gCur = parentOf.get(n.nodeId);
        let gHops = 0;
        while (gCur !== undefined && ++gHops <= 200) {
          const gAnc = byId.get(gCur);
          if (!gAnc || ROOT_ROLES.has(gAnc.role?.value)) break;
          const gRole = gAnc.role?.value;
          if (gRole === 'group' || gRole === 'radiogroup' || gRole === 'fieldset') {
            const gName = String(gAnc.name?.value ?? '');
            const gSources = collectAxSourceList(gAnc.name);
            if ((gName && matchesSecretText(gName, groupRe)) || gSources.some((s) => matchesSecretText(s, groupRe))) {
              groupSecret = true;
              break;
            }
            if (Number.isInteger(gAnc.backendDOMNodeId)) groupBackends.push(gAnc.backendDOMNodeId);
          }
          gCur = parentOf.get(gCur);
        }
        if (gHops > 200) groupSecret = true;
      }
      if (textLike && (nameSecret || descSecret || groupSecret)) {
        secret.add(n.nodeId);
        return;
      }
      const hasLabel = Boolean(primaryLabel || nameSources.length > 0);
      const hasDesc = Boolean(primaryDesc || descSources.length > 0);
      const verdict = idx < FIELDS_CHECKED && Number.isInteger(n.backendDOMNodeId)
        ? await classifyOnce(`f:${n.nodeId}:${textLike ? 1 : 0}:${hasLabel ? 1 : 0}:${hasDesc ? 1 : 0}`, n.backendDOMNodeId, hasLabel, textLike, hasDesc)
        : null;
      if (!verdict || verdict.secret) {
        secret.add(n.nodeId);
        return;
      }
      // Verify enclosing AX group/fieldset providers are not unobservable `:defined` custom `ElementInternals` group providers (Round 24 P1-2).
      if (textLike && groupBackends.length > 0) {
        for (const gb of groupBackends) {
          const gv = await classifyOnce(`g:${gb}`, gb, false, false, false, true);
          if (!gv || gv.secret) { secret.add(n.nodeId); return; }
        }
      }
    }));
  }
  const fieldAncestors = new Set();
  const fieldToAncestors = new Map();
  for (const f of fields) {
    if (secret.has(f.nodeId) || drop.has(f.nodeId)) continue;
    const ancs = [];
    let cur = parentOf.get(f.nodeId);
    while (cur !== undefined) {
      const anc = byId.get(cur);
      if (!anc) break;
      if (Number.isInteger(anc.backendDOMNodeId) && !ROOT_ROLES.has(anc.role?.value)) {
        fieldAncestors.add(anc.backendDOMNodeId);
        ancs.push(anc.backendDOMNodeId);
      }
      cur = parentOf.get(cur);
    }
    if (ancs.length) fieldToAncestors.set(f.nodeId, ancs);
  }
  const checkedAncestors = new Set(Array.from(fieldAncestors).slice(0, FIELDS_CHECKED));
  const failedAncestors = new Set();
  const ancList = Array.from(checkedAncestors);
  for (let i = 0; i < ancList.length; i += GUARD_RESOLVE_CONCURRENCY) {
    const batch = ancList.slice(i, i + GUARD_RESOLVE_CONCURRENCY);
    await Promise.all(batch.map(async (backendNodeId) => {
      const verdict = await classifyOnce(`a:${backendNodeId}`, backendNodeId, false, false, false);
      if (!verdict) failedAncestors.add(backendNodeId);
      else if (verdict.marked) markBackend(backendNodeId);
    }));
  }
  for (const [fid, ancs] of fieldToAncestors) {
    if (ancs.some((id) => !checkedAncestors.has(id) || failedAncestors.has(id))) secret.add(fid);
  }
  if (!secret.size && !taintedBackends.size && !scrubRoot.size && !scrubMeta.size && !(enclosingSourceIds?.size)) {
    const plainOut = [];
    for (let i = 0; i < nodes.length; i++) {
      if ((i & 511) === 0 && timedOut()) return failBudget();
      plainOut.push(projectAxNode(nodes[i], 'plain', null));
    }
    return plainOut;
  }
  if (timedOut()) return failBudget();
  const collectAxLabelDescRefs = (node, budget = null) => {
    const refs = new Set();
    if (!node || typeof node !== 'object' || budget?.exceeded) return refs;
    collectAxValueRefs(node.name, refs, 0, budget);
    collectAxValueRefs(node.description, refs, 0, budget);
    for (const p of node.properties ?? []) {
      if (budget?.exceeded) return refs;
      if (p?.name === 'labelledby' || p?.name === 'describedby') collectAxValueRefs(p.value, refs, 0, budget);
    }
    return refs;
  };
  const fieldAncestorNodes = new Set();
  for (let i = 0; i < fields.length; i++) {
    if ((i & 255) === 0 && timedOut()) return failBudget();
    let cur = parentOf.get(fields[i].nodeId);
    while (cur !== undefined) {
      if (fieldAncestorNodes.has(cur)) break;
      fieldAncestorNodes.add(cur);
      cur = parentOf.get(cur);
    }
  }
  // Build reverse-dependency index once (`backendDOMNodeId -> referencing AX nodeIds`) so transitive taint propagation runs in O(N + E) with bounded work/deadline checks (Round 35 P2-3, Round 36 P2-4).
  const refsByBackend = new Map();
  const refBudget = { edges: 0, maxEdges: AX_REF_EDGES_MAX, exceeded: false };
  for (let i = 0; i < nodes.length; i++) {
    if ((i & 255) === 0 && timedOut()) return failBudget();
    const n = nodes[i];
    const refs = collectAxNodeRefs(n, refBudget);
    if (refBudget.exceeded) return failBudget();
    for (const bid of refs) {
      let set = refsByBackend.get(bid);
      if (!set) { set = new Set(); refsByBackend.set(bid, set); }
      set.add(n.nodeId);
    }
  }
  const secretQueue = [];
  const secretQueued = new Set();
  const scrubQueue = [];
  const scrubQueued = new Set();
  const taintQueue = [];
  const taintQueued = new Set();
  const enqueueTaintBackend = (bid) => {
    if (!Number.isInteger(bid)) return;
    taintedBackends.add(bid);
    if (!taintQueued.has(bid)) { taintQueued.add(bid); taintQueue.push(bid); }
  };
  const enqueueTaintNode = (node) => {
    if (Number.isInteger(node?.backendDOMNodeId)) enqueueTaintBackend(node.backendDOMNodeId);
  };
  const enqueueSecret = (nid) => {
    secret.add(nid);
    scrubMeta.delete(nid);
    if (!secretQueued.has(nid)) { secretQueued.add(nid); secretQueue.push(nid); }
  };
  const enqueueScrub = (nid) => {
    if (secret.has(nid) || drop.has(nid)) return;
    scrubMeta.add(nid);
    if (!scrubQueued.has(nid)) { scrubQueued.add(nid); scrubQueue.push(nid); }
  };
  const dropUnder = (id) => {
    const stack = [id];
    while (stack.length) {
      const cur = stack.pop();
      for (const c of byId.get(cur)?.childIds ?? []) {
        if (!drop.has(c)) {
          drop.add(c);
          enqueueTaintNode(byId.get(c));
          stack.push(c);
        }
      }
    }
  };
  const processedSecretLabelSources = new Set();
  const scrubEnclosingSource = (rootId) => {
    const walkStack = [rootId];
    const visited = new Set();
    while (walkStack.length) {
      const nid = walkStack.pop();
      if (nid === undefined || visited.has(nid)) continue;
      visited.add(nid);
      const node = byId.get(nid);
      if (!node || secret.has(nid) || drop.has(nid)) continue;
      if (ROOT_ROLES.has(node.role?.value)) {
        if (!scrubRoot.has(nid)) { scrubRoot.add(nid); enqueueTaintNode(node); }
        continue;
      }
      if (!scrubMeta.has(nid)) { enqueueScrub(nid); enqueueTaintNode(node); }
      for (const cid of node.childIds ?? []) {
        if (secret.has(cid) || drop.has(cid)) continue;
        const child = byId.get(cid);
        if (!child || isFieldNode(child)) continue;
        if (fieldAncestorNodes.has(cid)) {
          walkStack.push(cid);
        } else {
          drop.add(cid);
          enqueueTaintNode(child);
          dropUnder(cid);
        }
      }
    }
  };
  const redactSecretFieldSources = (fieldNodeId) => {
    if (processedSecretLabelSources.has(fieldNodeId)) return;
    processedSecretLabelSources.add(fieldNodeId);
    const fieldNode = byId.get(fieldNodeId);
    if (!fieldNode || !isFieldNode(fieldNode)) return;
    const srcBackends = collectAxLabelDescRefs(fieldNode);
    const targetNodeIds = new Set();
    for (const bid of srcBackends) {
      enqueueTaintBackend(bid);
      for (const nid of byBackend.get(bid) ?? []) targetNodeIds.add(nid);
    }
    let ancId = parentOf.get(fieldNodeId);
    let ancHops = 0;
    while (ancId !== undefined && ++ancHops <= 50) {
      const ancNode = byId.get(ancId);
      if (!ancNode || ROOT_ROLES.has(ancNode.role?.value)) break;
      const ancRole = ancNode.role?.value;
      if (ancRole === 'LabelText' || ancRole === 'label') targetNodeIds.add(ancId);
      ancId = parentOf.get(ancId);
    }
    for (const srcNid of targetNodeIds) {
      if (srcNid === fieldNodeId || secret.has(srcNid) || drop.has(srcNid)) continue;
      const srcNode = byId.get(srcNid);
      if (!srcNode) continue;
      if (ROOT_ROLES.has(srcNode.role?.value)) {
        if (!scrubRoot.has(srcNid)) { scrubRoot.add(srcNid); enqueueTaintNode(srcNode); }
      } else if (!fieldAncestorNodes.has(srcNid)) {
        enqueueSecret(srcNid);
        enqueueTaintNode(srcNode);
        dropUnder(srcNid);
      } else {
        scrubEnclosingSource(srcNid);
      }
    }
  };
  if (enclosingSourceIds?.size) {
    for (const bid of enclosingSourceIds) {
      enqueueTaintBackend(bid);
      for (const nid of byBackend.get(bid) ?? []) {
        if (secret.has(nid) || drop.has(nid)) continue;
        const srcNode = byId.get(nid);
        if (!srcNode) continue;
        if (ROOT_ROLES.has(srcNode.role?.value)) {
          if (!scrubRoot.has(nid)) { scrubRoot.add(nid); enqueueTaintNode(srcNode); }
        } else if (!fieldAncestorNodes.has(nid)) {
          enqueueSecret(nid);
          enqueueTaintNode(srcNode);
          dropUnder(nid);
        } else {
          scrubEnclosingSource(nid);
        }
      }
    }
  }
  for (const id of Array.from(secret)) enqueueSecret(id);
  for (const id of Array.from(scrubMeta)) enqueueScrub(id);
  for (const bid of Array.from(taintedBackends)) enqueueTaintBackend(bid);
  let secretHead = 0;
  let scrubHead = 0;
  let taintHead = 0;
  let workSteps = 0;
  while (secretHead < secretQueue.length || scrubHead < scrubQueue.length || taintHead < taintQueue.length) {
    if ((++workSteps & 255) === 0 && timedOut()) return failBudget();
    if (secretHead < secretQueue.length) {
      const id = secretQueue[secretHead++];
      const node = byId.get(id);
      enqueueTaintNode(node);
      dropUnder(id);
      redactSecretFieldSources(id);
      let cur = parentOf.get(id);
      while (cur !== undefined) {
        const anc = byId.get(cur);
        if (!anc || ROOT_ROLES.has(anc.role?.value)) break;
        if (!secret.has(anc.nodeId) && !drop.has(anc.nodeId)) {
          if (isFieldNode(anc)) {
            enqueueSecret(anc.nodeId);
            enqueueTaintNode(anc);
            dropUnder(anc.nodeId);
          } else if (!scrubMeta.has(anc.nodeId)) {
            enqueueScrub(anc.nodeId);
            enqueueTaintNode(anc);
          } else {
            break;
          }
        } else {
          break;
        }
        cur = parentOf.get(cur);
      }
      continue;
    }
    if (scrubHead < scrubQueue.length) {
      const id = scrubQueue[scrubHead++];
      if (secret.has(id) || drop.has(id)) continue;
      let cur = parentOf.get(id);
      while (cur !== undefined) {
        const anc = byId.get(cur);
        if (!anc || ROOT_ROLES.has(anc.role?.value)) break;
        if (secret.has(anc.nodeId) || drop.has(anc.nodeId) || scrubMeta.has(anc.nodeId)) break;
        enqueueScrub(anc.nodeId);
        enqueueTaintNode(anc);
        cur = parentOf.get(cur);
      }
      continue;
    }
    const bid = taintQueue[taintHead++];
    const referencing = refsByBackend.get(bid);
    if (!referencing) continue;
    for (const refNodeId of referencing) {
      if (secret.has(refNodeId) || drop.has(refNodeId)) continue;
      const refNode = byId.get(refNodeId);
      if (!refNode) continue;
      if (ROOT_ROLES.has(refNode.role?.value)) {
        if (!scrubRoot.has(refNodeId)) {
          scrubRoot.add(refNodeId);
          enqueueTaintNode(refNode);
        }
      } else if (!scrubMeta.has(refNodeId)) {
        enqueueScrub(refNodeId);
        enqueueTaintNode(refNode);
      }
    }
  }
  const out = [];
  for (let i = 0; i < nodes.length; i++) {
    if ((i & 511) === 0 && timedOut()) return failBudget();
    const n = nodes[i];
    if (drop.has(n.nodeId)) continue;
    out.push(projectAxNode(n, secret.has(n.nodeId) ? 'secret' : (scrubMeta.has(n.nodeId) || scrubRoot.has(n.nodeId)) ? 'scrubbed' : 'plain', drop));
  }
  return out;
}

/**
 * Installs closed-root + overlapping pre-reader light-DOM observation synchronously in one extension-world scan (`t0`),
 * arms the isolated-world reader guard (`t1`), and drains & hands off pre-reader observation via `verifyClosedGuardInExtWorld` (`t1+`)
 * so `[t0, t1+] ∪ [t1, seal]` leaves zero unobserved interval across light DOM, open shadow DOM, and closed shadow DOM (Round 25 P1-1)
 * WITHOUT taking `Accessibility.getFullAXTree` yet so all included frames are continuously observed before the first AX snapshot (Round 31 P1-2).
 */
async function armTreeFrame(frameId, targetFrameId, extFrameId, armClosedAndVerifyFrame, closedToken, homeOrigin, usedDocTokens, deadlineAt, cleanOwnerNodeIds = []) {
  const empty = { failed: true, contextId: null, token: null, docToken: null, extFrameId: extFrameId ?? null, frameId, cdpFrameId: targetFrameId, raw: null, cleaned: null, sealed: true, armAttempted: false, invalidated: false };
  if (!targetFrameId || !Number.isInteger(extFrameId) || Date.now() > deadlineAt) return empty;
  const expectedClosed = await armClosedAndVerifyFrame();
  if (!expectedClosed?.docToken || Date.now() > deadlineAt) return empty;
  const token = `g${++guardTokenSeq}`;
  const created = await withTimeout(cmd('Page.createIsolatedWorld', { frameId: targetFrameId, worldName: READER }), deadlineAt - Date.now(), null);
  const contextId = Number.isInteger(created?.executionContextId) ? created.executionContextId : null;
  if (contextId === null) return { failed: true, contextId: null, token, docToken: null, extFrameId, frameId, cdpFrameId: targetFrameId, raw: null, cleaned: null, sealed: true, armAttempted: false, invalidated: false };
  if (Array.isArray(cleanOwnerNodeIds) && cleanOwnerNodeIds.length > 0 && Date.now() <= deadlineAt) {
    const ownerGroup = `impeccable-css-${token}`;
    let ownerGroupDispatched = false;
    try {
      const resolvedIds = [];
      for (const backendNodeId of cleanOwnerNodeIds.slice(0, 16)) {
        if (!Number.isInteger(backendNodeId) || Date.now() > deadlineAt) break;
        ownerGroupDispatched = true;
        const resolved = await withTimeout(
          cmd('DOM.resolveNode', { backendNodeId, executionContextId: contextId, objectGroup: ownerGroup }),
          Math.min(500, deadlineAt - Date.now()),
          null,
        );
        const oid = resolved?.object?.objectId;
        if (typeof oid === 'string' && oid) resolvedIds.push(oid);
      }
      if (resolvedIds.length > 0 && Date.now() <= deadlineAt) {
        await withTimeout(
          cmd('Runtime.callFunctionOn', {
            objectId: resolvedIds[0],
            functionDeclaration: registerCleanSheetOwnersInWorld.toString(),
            arguments: [{ value: token }, ...resolvedIds.slice(1).map((objectId) => ({ objectId }))],
            returnByValue: true,
          }),
          Math.min(500, deadlineAt - Date.now()),
          null,
        );
      }
    } finally {
      if (ownerGroupDispatched) {
        await withTimeout(cmd('Runtime.releaseObjectGroup', { objectGroup: ownerGroup }), GUARD_CLEANUP_MS, undefined);
      }
    }
  }
  // Track attempted arms separately from confirmed cleanup and cancel late-resolving timed-out arms (Round 10 P3-5).
  let armTimedOut = false;
  const armPromise = cmd('Runtime.evaluate', {
    expression: `(${armTreeGuardInWorld})(${JSON.stringify(token)}, ${JSON.stringify(homeOrigin)}, ${JSON.stringify(SECRET_NAME.source)}, (${normalizeSecretText}), ${GUARD_NODES_MAX}, ${GUARD_FLAGGED_MAX}, ${GUARD_ENTRIES_MAX}, ${GUARD_TTL_MS}, ${JSON.stringify(STRONG_SECRET_DESC.source)}, (${isOrdinaryFieldName}))`,
    contextId,
    returnByValue: true,
  }).then((r) => {
    const v = r && !r.exceptionDetails ? r.result?.value : null;
    if (armTimedOut && v?.armed === true && v.token === token) {
      void cmd('Runtime.evaluate', {
        expression: `(${cancelTreeGuardInWorld})(${JSON.stringify(token)})`,
        contextId,
        returnByValue: true,
      }).catch(() => undefined);
    }
    return r;
  }, () => null);
  const pre = await withTimeout(armPromise, deadlineAt - Date.now(), null, () => { armTimedOut = true; });
  const preVal = pre && !pre.exceptionDetails ? pre.result?.value : null;
  if (preVal?.armed !== true || preVal.token !== token || preVal.overflow === true) {
    const confirmedDisconnected = Boolean(preVal && preVal.token === token && (preVal.armed === false || preVal.overflow === true));
    return { failed: true, contextId, token, docToken: null, extFrameId, frameId, cdpFrameId: targetFrameId, raw: null, cleaned: null, sealed: confirmedDisconnected, armAttempted: true, invalidated: false };
  }
  // Verify document-identity binding AND drain/hand off `pre-reader` observers AFTER `armTreeGuardInWorld` is armed so zero unobserved gap exists (Round 7 P1-2, Round 25 P1-1).
  const extIds = walk?.extContexts?.get(targetFrameId);
  if (!extIds?.size) return { failed: true, contextId, token, docToken: null, extFrameId, frameId, cdpFrameId: targetFrameId, raw: null, cleaned: null, sealed: false, armAttempted: true, invalidated: false };
  let docToken = null;
  for (const extCtxId of extIds) {
    if (Date.now() > deadlineAt) break;
    const bound = await withTimeout(cmd('Runtime.evaluate', {
      expression: `(${verifyClosedGuardInExtWorld})(${JSON.stringify(closedToken)}, ${JSON.stringify(homeOrigin)})`,
      contextId: extCtxId,
      returnByValue: true,
    }), deadlineAt - Date.now(), null);
    const val = bound && !bound.exceptionDetails ? bound.result?.value : null;
    if (val?.ok === true && val.docToken === expectedClosed.docToken && !usedDocTokens.has(val.docToken)) {
      docToken = val.docToken;
      break;
    }
  }
  if (!docToken) return { failed: true, contextId, token, docToken: null, extFrameId, frameId, cdpFrameId: targetFrameId, raw: null, cleaned: null, sealed: false, armAttempted: true, invalidated: false };
  usedDocTokens.add(docToken);
  return { failed: false, contextId, token, docToken, extFrameId: expectedClosed.frameId, frameId, cdpFrameId: targetFrameId, raw: null, cleaned: null, sealed: false, armAttempted: true, invalidated: false };
}

/**
 * The walked tab's accessibility tree, as a screen reader starts from it: the top document's, and each frame's of the
 * same site by its frame element (another site's is listed as null, never read), with each secret field by its role only.
 * Serialized per worker; enforces a real end-to-end timeout and bounded cleanup (P2-7), arms closed-root guards per
 * selected frame (top frame first, then up to `FRAMES_MAX` visible same-origin children, Round 8 P2-5), binds every
 * read CDP frame 1-to-1 to its own closed-root guard document token (Round 7 P1-2), keeps parent observers armed until
 * final seal (P1-1, P2-6), contains child-frame failures to their branches, and reports `titleRedacted` (P1-4).
 */
function hearTree() {
  const HEAR_TREE_ATTEMPTS = 3;
  const run = async () => {
    const tabId = walk?.tabId;
    if (!tabId || typeof chrome?.scripting?.executeScript !== 'function') return { nodes: [], frames: [], titleRedacted: true, unavailable: true, retryable: false };
    const deadlineAt = Date.now() + GUARD_DEADLINE_MS;
    const initRes = await withTimeout(cmd('Page.getFrameTree'), deadlineAt - Date.now(), null);
    if (!initRes?.frameTree) return { nodes: [], frames: [], titleRedacted: true, unavailable: true, retryable: false };
    const home = webOrigin(initRes.frameTree.frame.url);
    const closedToken = `c${++guardTokenSeq}`;
    const armedClosedFrames = new Map();
    const attemptedClosedFrameIds = new Set();
    const usedExtFrameIds = new Set([0]);
    const armClosedForFrame = async (extFrameId) => {
      if (!Number.isInteger(extFrameId) || Date.now() > deadlineAt) return null;
      attemptedClosedFrameIds.add(extFrameId);
      let closedArmTimedOut = false;
      const execPromise = Promise.resolve(chrome.scripting.executeScript({
        target: { tabId, frameIds: [extFrameId] },
        injectImmediately: true,
        func: armClosedRootGuard,
        args: [closedToken, home, SECRET_NAME.source, GUARD_NODES_MAX, GUARD_ENTRIES_MAX, GUARD_TTL_MS, STRONG_SECRET_DESC.source],
      })).then((lateRes) => {
        if (closedArmTimedOut && Array.isArray(lateRes)) {
          const hit = lateRes.find((item) => item?.frameId === extFrameId);
          if (hit?.result?.ok && hit.result.token === closedToken) {
            void Promise.resolve(chrome.scripting.executeScript({
              target: { tabId, frameIds: [extFrameId] },
              injectImmediately: true,
              func: cancelClosedRootGuard,
              args: [closedToken],
            })).catch(() => undefined);
          }
        }
        return lateRes;
      }, () => null);
      const res = await withTimeout(execPromise, deadlineAt - Date.now(), null, () => { closedArmTimedOut = true; });
      if (!Array.isArray(res)) return null;
      const r = res.find((item) => item?.frameId === extFrameId);
      if (!r?.result?.ok || r.result.token !== closedToken || typeof r.result.docToken !== 'string' || !r.result.docToken) return null;
      const info = { frameId: extFrameId, documentId: r.documentId ?? null, docToken: r.result.docToken };
      armedClosedFrames.set(extFrameId, info);
      if (r.result.excluded === true || r.result.closedTainted === true) return null;
      return info;
    };
    let webNavFramesPromise = null;
    const getWebNavFrames = () => {
      if (!webNavFramesPromise) {
        webNavFramesPromise = typeof chrome?.webNavigation?.getAllFrames === 'function'
          ? withTimeout(chrome.webNavigation.getAllFrames({ tabId }), deadlineAt - Date.now(), null)
          : Promise.resolve(null);
      }
      return webNavFramesPromise;
    };
    const resolveChildExtFrameId = async (cdpFrameId, parentExtFrameId, cdpUrl) => {
      const navFrames = await getWebNavFrames();
      if (!Array.isArray(navFrames) || Date.now() > deadlineAt) return null;
      const isBlank = (u) => u === 'about:blank' || u === 'about:srcdoc';
      const candidates = navFrames.filter((f) => {
        if (!Number.isInteger(f?.frameId) || f.frameId === 0 || usedExtFrameIds.has(f.frameId)) return false;
        if (f.parentFrameId !== parentExtFrameId) return false;
        if (typeof f.url === 'string' && f.url && typeof cdpUrl === 'string' && cdpUrl) {
          if (f.url !== cdpUrl && !(isBlank(f.url) && isBlank(cdpUrl))) return false;
        }
        return true;
      });
      if (candidates.length === 0 || candidates.length > CHILD_PROBE_MAX) return null;
      if (candidates.length === 1) return candidates[0].frameId;
      const bindToken = `b${++guardTokenSeq}`;
      const probed = await withTimeout(chrome.scripting.executeScript({
        target: { tabId, frameIds: candidates.map((c) => c.frameId) },
        injectImmediately: true,
        func: probeFrameBind,
        args: [bindToken],
      }), deadlineAt - Date.now(), null);
      if (!Array.isArray(probed)) return null;
      const byProbe = new Map();
      for (const r of probed) {
        if (Number.isInteger(r?.frameId) && typeof r.result === 'string' && r.result) byProbe.set(r.result, r.frameId);
      }
      if (!byProbe.size) return null;
      await withTimeout(cmd('Page.getFrameTree'), deadlineAt - Date.now(), null);
      const extIds = walk?.extContexts?.get(cdpFrameId);
      if (!extIds?.size) return null;
      for (const extCtxId of extIds) {
        if (Date.now() > deadlineAt) break;
        const read = await withTimeout(cmd('Runtime.evaluate', {
          expression: `(${readFrameBind})(${JSON.stringify(bindToken)})`,
          contextId: extCtxId,
          returnByValue: true,
        }), deadlineAt - Date.now(), null);
        const val = read && !read.exceptionDetails ? read.result?.value : null;
        if (typeof val === 'string' && byProbe.has(val)) return byProbe.get(val);
      }
      return null;
    };
    const armedEntries = [];
    const childSpecs = [];
    const usedDocTokens = new Set();
    let topEntry = null;
    const postOkDocTokens = new Set();
    const finalizedClosedFrameIds = new Set();
    let closedFinished = false;
    let lastUnstable = false;
    let lastRetryable = false;
    const finalizeClosedGuards = async () => {
      if (closedFinished) return;
      closedFinished = true;
      const armedClosedIds = Array.from(armedClosedFrames.keys());
      if (armedClosedIds.length === 0) return;
      const closedPost = await withTimeout(chrome.scripting.executeScript({
        target: { tabId, frameIds: armedClosedIds },
        injectImmediately: true,
        func: finishClosedRootGuard,
        args: [closedToken, GUARD_NODES_MAX],
      }), GUARD_CLEANUP_MS, null);
      if (Array.isArray(closedPost)) {
        const seenPost = new Set();
        for (const r of closedPost) {
          if (!Number.isInteger(r?.frameId) || seenPost.has(r.frameId)) continue;
          const expected = armedClosedFrames.get(r.frameId);
          if (!expected) continue;
          seenPost.add(r.frameId);
          if (r.result && typeof r.result === 'object' && r.result.token === closedToken) {
            finalizedClosedFrameIds.add(r.frameId);
            if (r.result.ok && r.result.excluded !== true && r.result.closedTainted !== true && r.result.docToken === expected.docToken && (r.documentId ?? null) === expected.documentId) {
              postOkDocTokens.add(expected.docToken);
            }
          }
        }
      }
    };
    const ownerTab = walk;
    const readEpoch = ++domCssEpoch;
    const sendForOwner = (method) => (walk === ownerTab && walk?.tabId === tabId ? cmd(method) : Promise.resolve());
    const sheetFrameById = new Map();
    const sheetsByFrame = new Map();
    const dirtyCssFrames = new Set();
    let cssDirtyUnknown = false;
    const isFrameCssDirty = (fid) => cssDirtyUnknown || (Boolean(fid) && dirtyCssFrames.has(fid));
    const ALLOWED_EXTERNAL_AT_RULES = new Set([
      'charset', 'namespace', 'font-face', 'media', 'supports', 'layer',
      'container', 'scope', 'starting-style', 'page', 'font-palette-values',
      'font-feature-values', 'document', 'keyframes', '-webkit-keyframes',
    ]);
    const FORBIDDEN_EXTERNAL_CSS_PROPS = new Set([
      'content', 'all', 'counter-reset', 'counter-increment', 'counter-set', 'quotes',
    ]);
    const FORBIDDEN_EXTERNAL_KF_PROPS = new Set([
      'content', 'display', 'visibility', 'content-visibility', 'all',
      'counter-reset', 'counter-increment', 'counter-set', 'quotes',
      'animation', 'animation-name', 'transition', 'transition-property',
    ]);
    // Bounded CSS Syntax Level 3 tokenizer with escape decoding, strict at-rule allowlist, stateful benign `@keyframes` verification, and balanced delimiters: rejects any `@import`, `content:`, `all:`, counter/quote properties, unsafe/empty `@keyframes`, or syntax/escape anomalies (Round 41 P1-2, Round 42 P2-2).
    const isCleanExternalCssText = (text) => {
      if (typeof text !== 'string' || text.length > 256_000 || text.includes('\0')) return false;
      const len = text.length;
      let i = 0;
      let braceDepth = 0;
      let parenDepth = 0;
      let bracketDepth = 0;
      let lastIdent = '';
      let keyframesPending = false;
      let keyframesBraceDepth = -1;
      let kfStepCount = 0;
      let kfStepHasProp = false;
      let kfExpectProp = false;
      const isNl = (ch) => ch === '\n' || ch === '\r' || ch === '\f';
      const isWs = (ch) => ch === ' ' || ch === '\t' || isNl(ch);
      const isHex = (ch) => (ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F');
      const isIdentStartCode = (c) => (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || c === 95 || c >= 0x80;
      const isIdentCode = (c) => isIdentStartCode(c) || (c >= 48 && c <= 57) || c === 45;
      const readEscape = () => {
        i += 1;
        if (i >= len || isNl(text[i])) return null;
        if (isHex(text[i])) {
          let hex = '';
          while (i < len && hex.length < 6 && isHex(text[i])) hex += text[i++];
          if (i < len && isWs(text[i])) {
            if (text[i] === '\r' && text[i + 1] === '\n') i += 2;
            else i += 1;
          }
          const cp = Number.parseInt(hex, 16);
          if (!Number.isFinite(cp) || cp === 0 || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) return '\ufffd';
          return String.fromCodePoint(cp);
        }
        return text[i++];
      };
      const startsIdentAt = (pos) => {
        if (pos >= len) return false;
        const ch = text[pos];
        if (ch === '\\') return pos + 1 < len && !isNl(text[pos + 1]);
        if (ch === '-') {
          if (pos + 1 >= len) return false;
          const nch = text[pos + 1];
          if (nch === '-') return true;
          if (nch === '\\') return pos + 2 < len && !isNl(text[pos + 2]);
          return isIdentStartCode(text.charCodeAt(pos + 1));
        }
        return isIdentStartCode(text.charCodeAt(pos));
      };
      const readIdent = () => {
        let out = '';
        while (i < len) {
          const ch = text[i];
          if (ch === '\\') {
            const esc = readEscape();
            if (esc === null) return null;
            out += esc;
          } else if (isIdentCode(text.charCodeAt(i))) {
            out += ch;
            i += 1;
          } else {
            break;
          }
        }
        return out;
      };
      const skipComment = () => {
        i += 2;
        while (i + 1 < len) {
          if (text[i] === '*' && text[i + 1] === '/') { i += 2; return true; }
          i += 1;
        }
        return false;
      };
      const skipString = (q) => {
        i += 1;
        while (i < len) {
          const ch = text[i];
          if (ch === q) { i += 1; return true; }
          if (isNl(ch)) return false;
          if (ch === '\\') {
            i += 1;
            if (i >= len) return false;
            if (text[i] === '\r' && text[i + 1] === '\n') i += 2;
            else if (isNl(text[i])) i += 1;
            else { i -= 1; if (readEscape() === null) return false; }
          } else {
            i += 1;
          }
        }
        return false;
      };
      const skipUnquotedUrl = () => {
        while (i < len) {
          const ch = text[i];
          if (ch === ')') { i += 1; return true; }
          if (isWs(ch)) {
            while (i < len && isWs(text[i])) i += 1;
            if (i < len && text[i] === ')') { i += 1; return true; }
            return false;
          }
          const code = text.charCodeAt(i);
          if (ch === '"' || ch === "'" || ch === '(' || (code <= 0x1f && code !== 0x09) || code === 0x7f) return false;
          if (ch === '\\') {
            if (readEscape() === null) return false;
          } else {
            i += 1;
          }
        }
        return false;
      };
      while (i < len) {
        const ch = text[i];
        if (isWs(ch)) { i += 1; continue; }
        if (ch === '/' && text[i + 1] === '*') {
          if (!skipComment()) return false;
          continue;
        }
        if (ch === '"' || ch === "'") {
          if (!skipString(ch)) return false;
          lastIdent = '';
          continue;
        }
        if (ch === '@') {
          lastIdent = '';
          if (keyframesPending || keyframesBraceDepth >= 0) return false;
          if (!startsIdentAt(i + 1)) return false;
          i += 1;
          const atName = readIdent();
          const lowAt = atName ? atName.toLowerCase() : '';
          if (!lowAt || !ALLOWED_EXTERNAL_AT_RULES.has(lowAt)) return false;
          if (lowAt === 'keyframes' || lowAt === '-webkit-keyframes') {
            keyframesPending = true;
            kfStepCount = 0;
          }
          continue;
        }
        if (ch === ':') {
          const lowProp = lastIdent.toLowerCase();
          if (lowProp && FORBIDDEN_EXTERNAL_CSS_PROPS.has(lowProp)) return false;
          if (keyframesBraceDepth >= 0 && braceDepth === keyframesBraceDepth + 1) {
            if (!lowProp || lowProp.startsWith('--') || FORBIDDEN_EXTERNAL_KF_PROPS.has(lowProp)) return false;
            if (kfExpectProp) {
              kfStepHasProp = true;
              kfExpectProp = false;
            }
          }
          lastIdent = '';
          i += 1;
          continue;
        }
        if (ch === ';') {
          if (keyframesPending) return false;
          if (keyframesBraceDepth >= 0 && braceDepth === keyframesBraceDepth + 1) kfExpectProp = true;
          lastIdent = '';
          i += 1;
          continue;
        }
        if (ch === '{') {
          braceDepth += 1;
          if (keyframesPending) {
            keyframesPending = false;
            keyframesBraceDepth = braceDepth;
          } else if (keyframesBraceDepth >= 0) {
            if (braceDepth !== keyframesBraceDepth + 1) return false;
            kfStepCount += 1;
            kfStepHasProp = false;
            kfExpectProp = true;
          }
          lastIdent = '';
          i += 1;
          continue;
        }
        if (ch === '}') {
          if (keyframesPending) return false;
          if (keyframesBraceDepth >= 0) {
            if (braceDepth === keyframesBraceDepth + 1) {
              if (!kfStepHasProp) return false;
              kfExpectProp = false;
            } else if (braceDepth === keyframesBraceDepth) {
              if (kfStepCount === 0) return false;
              keyframesBraceDepth = -1;
            }
          }
          if (--braceDepth < 0) return false;
          lastIdent = '';
          i += 1;
          continue;
        }
        if (ch === '(') { parenDepth += 1; lastIdent = ''; i += 1; continue; }
        if (ch === ')') { if (--parenDepth < 0) return false; lastIdent = ''; i += 1; continue; }
        if (ch === '[') { bracketDepth += 1; lastIdent = ''; i += 1; continue; }
        if (ch === ']') { if (--bracketDepth < 0) return false; lastIdent = ''; i += 1; continue; }
        if (startsIdentAt(i)) {
          const ident = readIdent();
          if (ident === null) return false;
          if (i < len && text[i] === '(') {
            if (ident.toLowerCase() === 'url') {
              i += 1;
              while (i < len && isWs(text[i])) i += 1;
              if (i < len && (text[i] === '"' || text[i] === "'")) {
                parenDepth += 1;
              } else {
                if (!skipUnquotedUrl()) return false;
              }
            } else {
              parenDepth += 1;
              i += 1;
            }
            lastIdent = '';
          } else {
            lastIdent = ident;
          }
          continue;
        }
        if (ch === '\\') return false;
        lastIdent = '';
        i += 1;
      }
      return braceDepth === 0 && parenDepth === 0 && bracketDepth === 0 && !keyframesPending && keyframesBraceDepth === -1;
    };
    // Verify cross-origin external `<link>` stylesheets strictly by unambiguous DOM `ownerNode` identity (rejecting source-comment URLs, inline sheets, non-regular origins, and multi-sheet owners, Round 41 P1-3).
    const verifyCleanExternalSheetsForFrame = async (targetFrameId, frameOrigin) => {
      const sheetMap = targetFrameId ? sheetsByFrame.get(targetFrameId) : null;
      if (!sheetMap || sheetMap.size === 0 || Date.now() > deadlineAt || isFrameCssDirty(targetFrameId)) return [];
      const ownerCounts = new Map();
      for (const meta of sheetMap.values()) {
        if (Number.isInteger(meta?.ownerNode)) {
          ownerCounts.set(meta.ownerNode, (ownerCounts.get(meta.ownerNode) ?? 0) + 1);
        }
      }
      const candidates = [];
      let totalLen = 0;
      for (const [sid, meta] of sheetMap) {
        if (candidates.length >= 16) break;
        if (!meta || meta.origin !== 'regular' || meta.isInline || meta.hasSourceURL || meta.changed) continue;
        if (!Number.isInteger(meta.ownerNode) || ownerCounts.get(meta.ownerNode) !== 1) continue;
        const url = meta.sourceURL ?? '';
        if (!url || !/^https?:\/\//i.test(url)) continue;
        if (frameOrigin && webOrigin(url) === frameOrigin) continue;
        const len = Number(meta.length) || 0;
        if (len > 256_000 || totalLen + len > 512_000) continue;
        totalLen += len;
        candidates.push({ sid, ownerNode: meta.ownerNode });
      }
      if (!candidates.length) return [];
      const cleanOwners = [];
      await Promise.all(candidates.map(async ({ sid, ownerNode }) => {
        if (Date.now() > deadlineAt || isFrameCssDirty(targetFrameId)) return;
        const res = await withTimeout(cmd('CSS.getStyleSheetText', { styleSheetId: sid }), Math.min(500, deadlineAt - Date.now()), null);
        if (!isFrameCssDirty(targetFrameId) && isCleanExternalCssText(res?.text)) cleanOwners.push(ownerNode);
      }));
      return isFrameCssDirty(targetFrameId) ? [] : cleanOwners;
    };
    let watchingCss = false;
    let domEnabled = false;
    let cssEnabled = false;
    let cssDrainAttempted = false;
    const drainCssBarrier = async () => {
      cssDrainAttempted = true;
      if (!cssEnabled) return true;
      const ok = await withTimeout(
        Promise.resolve().then(() => sendForOwner('CSS.disable')).then(() => true, () => false),
        GUARD_CLEANUP_MS,
        false,
      );
      if (ok) {
        cssEnabled = false;
        return true;
      }
      return false;
    };
    const onCdpEvent = (method, params, sessionId) => {
      if (sessionId) return;
      if (method === 'CSS.styleSheetAdded') {
        const hdr = params?.header;
        const sid = hdr?.styleSheetId;
        const fid = typeof hdr?.frameId === 'string' && hdr.frameId ? hdr.frameId : null;
        if (sid && fid) {
          sheetFrameById.set(sid, fid);
          let map = sheetsByFrame.get(fid);
          if (!map) { map = new Map(); sheetsByFrame.set(fid, map); }
          map.set(sid, {
            sourceURL: typeof hdr?.sourceURL === 'string' ? hdr.sourceURL : '',
            length: Number(hdr?.length) || 0,
            origin: typeof hdr?.origin === 'string' ? hdr.origin : '',
            isInline: hdr?.isInline === true,
            hasSourceURL: hdr?.hasSourceURL === true,
            ownerNode: Number.isInteger(hdr?.ownerNode) ? hdr.ownerNode : null,
            changed: false,
          });
        }
        if (watchingCss) {
          if (fid) dirtyCssFrames.add(fid);
          else cssDirtyUnknown = true;
        }
      } else if (method === 'CSS.styleSheetChanged' || method === 'CSS.styleSheetRemoved') {
        const sid = params?.styleSheetId;
        const fid = sid ? sheetFrameById.get(sid) : null;
        if (method === 'CSS.styleSheetChanged' && sid && fid) {
          const prev = sheetsByFrame.get(fid)?.get(sid);
          if (prev) prev.changed = true;
        }
        if (method === 'CSS.styleSheetRemoved' && sid) {
          sheetFrameById.delete(sid);
          if (fid) sheetsByFrame.get(fid)?.delete(sid);
        }
        if (watchingCss) {
          if (fid) dirtyCssFrames.add(fid);
          else cssDirtyUnknown = true;
        }
      }
    };
    hooks.event.push(onCdpEvent);
    try {
      // Enable CDP CSSOM observation (`DOM` + `CSS`) before arming any guard, binding late-completion disable to the original debugger target & read epoch so timed-out enables never leak enabled domains or clobber a newer read (Round 16 P1-2, Round 17 P1-1, P2-6, Round 24 P2-6, Round 29 P2-4).
      let domEnableTimedOut = false;
      const domEnablePromise = Promise.resolve().then(() => sendForOwner('DOM.enable')).then((r) => {
        if (domEnableTimedOut && domCssEpoch === readEpoch) void sendForOwner('DOM.disable').catch(() => undefined);
        return r ?? {};
      }, () => null);
      const domOk = await withTimeout(domEnablePromise, deadlineAt - Date.now(), null, () => { domEnableTimedOut = true; });
      if (domOk !== null) domEnabled = true;
      let cssEnableTimedOut = false;
      const cssEnablePromise = domEnabled
        ? Promise.resolve().then(() => sendForOwner('CSS.enable')).then((r) => {
          if (cssEnableTimedOut && domCssEpoch === readEpoch) void sendForOwner('CSS.disable').catch(() => undefined);
          return r ?? {};
        }, () => null)
        : Promise.resolve(null);
      const cssOk = domEnabled ? await withTimeout(cssEnablePromise, deadlineAt - Date.now(), null, () => { cssEnableTimedOut = true; }) : null;
      if (cssOk !== null) cssEnabled = true;
      const cssGuardReady = Boolean(cssEnabled);
      if (cssGuardReady) watchingCss = true;
      const frameInfos = new Map();
      const childFramesByParent = new Map();
      const indexFrames = (tree) => {
        frameInfos.clear();
        childFramesByParent.clear();
        if (!tree) return;
        const list = (t) => {
          frameInfos.set(t.frame.id, t.frame);
          childFramesByParent.set(t.frame.id, (t.childFrames ?? []).map((c) => c.frame));
          for (const c of t.childFrames ?? []) list(c);
        };
        list(tree);
      };
      indexFrames(initRes.frameTree);
      const topReady = Boolean(cssGuardReady && initRes.frameTree?.frame?.id);
      const ours = (info) => {
        const url = info?.url;
        if (typeof url !== 'string') return false;
        if (url === 'about:blank' || url === 'about:srcdoc') {
          if (home && home !== 'null' && typeof info.securityOrigin === 'string' && info.securityOrigin && info.securityOrigin !== home) return false;
          return true;
        }
        return Boolean(home && home !== 'null' && webOrigin(url) === home);
      };
      // Classify one backendNodeId inside its frame's isolated world without copying DOM attributes across CDP (Round 9 P2-4).
      const makeClassifier = (contextId, token) => async (backendNodeId, label, textLike, description = '', checkGroup = false) => {
        if (Date.now() > deadlineAt) return null;
        let timedOut = false;
        const resolvePromise = cmd('DOM.resolveNode', { backendNodeId, executionContextId: contextId })
          .then((r) => {
            const lateId = r?.object?.objectId;
            if (timedOut && lateId) void cmd('Runtime.releaseObject', { objectId: lateId }).catch(() => undefined);
            return r;
          }, () => null);
        const resolved = await withTimeout(resolvePromise, deadlineAt - Date.now(), null, () => { timedOut = true; });
        const objectId = resolved?.object?.objectId;
        if (!objectId) return null;
        try {
          const hit = await withTimeout(cmd('Runtime.callFunctionOn', {
            objectId,
            functionDeclaration: classifyNodeInWorld.toString(),
            arguments: [
              { value: token },
              { value: typeof label === 'boolean' ? label : String(label ?? '') },
              { value: Boolean(textLike) },
              { value: typeof description === 'boolean' ? description : String(description ?? '') },
              { value: Boolean(checkGroup) },
            ],
            returnByValue: true,
          }), deadlineAt - Date.now(), null);
          const v = hit && !hit.exceptionDetails ? hit.result?.value : null;
          return v && typeof v === 'object' && typeof v.secret === 'boolean' && typeof v.marked === 'boolean' ? v : null;
        } finally {
          await withTimeout(cmd('Runtime.releaseObject', { objectId }), GUARD_CLEANUP_MS, undefined);
        }
      };
      const ownerMaps = new Map();
      const getOwnerMap = async (parentCdpFrameId) => {
        if (ownerMaps.has(parentCdpFrameId)) return ownerMaps.get(parentCdpFrameId);
        const map = new Map();
        const kids = (childFramesByParent.get(parentCdpFrameId) ?? []).filter((f) => ours(f));
        const capped = kids.length > FRAME_OWNERS_MAX;
        for (const child of kids.slice(0, FRAME_OWNERS_MAX)) {
          if (Date.now() > deadlineAt) break;
          const own = await withTimeout(cmd('DOM.getFrameOwner', { frameId: child.id }), deadlineAt - Date.now(), null);
          if (Number.isInteger(own?.backendNodeId)) map.set(own.backendNodeId, child.id);
        }
        const entry = { map, capped };
        ownerMaps.set(parentCdpFrameId, entry);
        return entry;
      };
      const sanitizeEntry = async (entry) => {
        if (entry.failed || !entry.token || entry.contextId === null) return entry;
        if (!Array.isArray(entry.raw) || entry.raw.length > AX_NODES_MAX) {
          entry.failed = true;
          return entry;
        }
        entry.classifyNode = makeClassifier(entry.contextId, entry.token);
        const post = await resolveGuardResult(entry.contextId, entry.token, entry.raw, deadlineAt);
        entry.sealed = post.sealed;
        entry.post = post;
        if (post.invalidated) entry.invalidated = true;
        if (post.retryable) entry.retryable = true;
        if (post.keptArmed) entry.keptArmed = true;
        if (!post.failed && entry.raw && Date.now() <= deadlineAt) {
          entry.cleaned = await withTimeout(withoutSecrets(entry.raw, {
            flaggedIds: post.flaggedIds,
            taintedOnlyIds: post.taintedOnlyIds,
            enclosingSourceIds: post.enclosingSourceIds,
            failed: false,
            rootTitleSecret: post.rootTitleSecret,
            deadlineAt,
            classifyNode: entry.classifyNode,
          }), deadlineAt - Date.now(), null);
          if (!entry.cleaned) entry.failed = true;
        }
        return entry;
      };
      const preArmedChildren = new Map();
      const usedEntries = new Set();
      // Pre-arm frame 0 AND every non-marked same-origin child frame BEFORE taking the very first `Accessibility.getFullAXTree` snapshot, keeping all guards continuously armed across benign top-frame retries until final seal (Round 14 P1-1, Round 23 P1-1, Round 31 P1-2).
      if (topReady && Date.now() <= deadlineAt) {
        for (let attempt = 0; attempt < HEAR_TREE_ATTEMPTS && Date.now() <= deadlineAt; attempt++) {
          // Reset attempt-scoped retry permission so an earlier benign retry can NEVER override a later sensitive failure (Round 15 P1-1).
          lastUnstable = false;
          lastRetryable = false;
          if (attempt === 0) {
            const topCleanOwners = await verifyCleanExternalSheetsForFrame(initRes.frameTree.frame.id, home);
            topEntry = await armTreeFrame(undefined, initRes.frameTree.frame.id, 0, async () => {
              const topClosed = await armClosedForFrame(0);
              if (!topClosed) return null;
              // Re-read Page.getFrameTree AFTER arming frame 0 so Runtime.executionContextCreated events arrive FIFO and URLs/origins/loaderIds are fresh (Round 7 P1-2).
              const frameRes = await withTimeout(cmd('Page.getFrameTree'), deadlineAt - Date.now(), null);
              if (frameRes?.frameTree) indexFrames(frameRes.frameTree);
              if (!frameRes?.frameTree || frameRes.frameTree.frame.id !== initRes.frameTree.frame.id || frameRes.frameTree.frame.loaderId !== initRes.frameTree.frame.loaderId) return null;
              return topClosed;
            }, closedToken, home, usedDocTokens, deadlineAt, topCleanOwners);
            armedEntries.push(topEntry);
            usedEntries.add(topEntry);
            if (!topEntry.failed && topEntry.token && topEntry.contextId !== null && Date.now() <= deadlineAt) {
              topEntry.classifyNode = makeClassifier(topEntry.contextId, topEntry.token);
              const preQueue = [topEntry];
              let preArmCount = 0;
              while (preQueue.length && preArmCount < FRAMES_MAX && Date.now() <= deadlineAt) {
                const parent = preQueue.shift();
                const { map: ownerMap } = await getOwnerMap(parent.cdpFrameId);
                for (const [ownerEl, childFrameId] of ownerMap) {
                  if (preArmCount >= FRAMES_MAX || Date.now() > deadlineAt) break;
                  if (preArmedChildren.has(childFrameId)) continue;
                  const iframeCheck = parent.classifyNode ? await parent.classifyNode(ownerEl, '', false) : null;
                  if (!iframeCheck || iframeCheck.marked || iframeCheck.hidden) continue;
                  const prevInfo = frameInfos.get(childFrameId);
                  if (!prevInfo || !ours(prevInfo)) continue;
                  const extFrameId = await resolveChildExtFrameId(childFrameId, parent.extFrameId, prevInfo?.url);
                  if (extFrameId === null) {
                    preArmedChildren.set(childFrameId, { entry: { failed: true }, prevLoaderId: prevInfo?.loaderId });
                    continue;
                  }
                  usedExtFrameIds.add(extFrameId);
                  preArmCount += 1;
                  const childCleanOwners = await verifyCleanExternalSheetsForFrame(childFrameId, home);
                  const childEntry = await armTreeFrame(childFrameId, childFrameId, extFrameId, async () => {
                    const childClosed = await armClosedForFrame(extFrameId);
                    if (!childClosed) return null;
                    const freshTree = await withTimeout(cmd('Page.getFrameTree'), deadlineAt - Date.now(), null);
                    if (freshTree?.frameTree) indexFrames(freshTree.frameTree);
                    const freshInfo = frameInfos.get(childFrameId);
                    if (!freshInfo || !ours(freshInfo) || freshInfo.loaderId !== prevInfo?.loaderId) return null;
                    return childClosed;
                  }, closedToken, home, usedDocTokens, deadlineAt, childCleanOwners);
                  armedEntries.push(childEntry);
                  preArmedChildren.set(childFrameId, { entry: childEntry, prevLoaderId: prevInfo?.loaderId });
                  if (!childEntry.failed && childEntry.token && childEntry.contextId !== null) {
                    childEntry.classifyNode = makeClassifier(childEntry.contextId, childEntry.token);
                    preQueue.push(childEntry);
                  }
                }
              }
              if (Date.now() <= deadlineAt) {
                topEntry.raw = (await withTimeout(cmd('Accessibility.getFullAXTree'), deadlineAt - Date.now(), null))?.nodes ?? null;
                await sanitizeEntry(topEntry);
              } else {
                topEntry.failed = true;
              }
            }
          } else {
            const rearmed = await withTimeout(cmd('Runtime.evaluate', {
              expression: `(${rearmTreeGuardInWorld})(${JSON.stringify(topEntry.token)})`,
              contextId: topEntry.contextId,
              returnByValue: true,
            }), deadlineAt - Date.now(), null);
            const rearmVal = rearmed && !rearmed.exceptionDetails ? rearmed.result?.value : null;
            if (!rearmVal || rearmVal.armed !== true || rearmVal.token !== topEntry.token) {
              topEntry.failed = true;
              topEntry.sealed = true;
              topEntry.invalidated = true;
              topEntry.retryable = false;
              topEntry.keptArmed = false;
              lastUnstable = true;
              lastRetryable = false;
              break;
            }
            const freshRaw = (await withTimeout(cmd('Accessibility.getFullAXTree'), deadlineAt - Date.now(), null))?.nodes ?? null;
            topEntry.raw = freshRaw;
            topEntry.cleaned = null;
            topEntry.failed = false;
            topEntry.sealed = false;
            topEntry.invalidated = false;
            topEntry.retryable = false;
            topEntry.keptArmed = false;
            topEntry.post = null;
            await sanitizeEntry(topEntry);
          }
          const topCssDirty = isFrameCssDirty(topEntry?.cdpFrameId);
          if (topEntry.failed || topEntry.post?.failed || !topEntry.cleaned || topCssDirty) {
            lastUnstable = Boolean(topCssDirty || topEntry.invalidated || topEntry.post?.invalidated);
            const canRetry = Boolean(!topCssDirty && (topEntry.retryable || topEntry.post?.retryable) && (topEntry.keptArmed || topEntry.post?.keptArmed) && topEntry.contextId !== null && topEntry.token && Date.now() < deadlineAt);
            lastRetryable = canRetry;
            if (canRetry && attempt + 1 < HEAR_TREE_ATTEMPTS) continue;
            break;
          }
          const queue = topEntry.cleaned.filter(isFrameNode).map((n) => ({ parent: topEntry, el: n.backendDOMNodeId }));
          if (queue.length > 0 && Date.now() <= deadlineAt) {
            const postTopTree = await withTimeout(cmd('Page.getFrameTree'), deadlineAt - Date.now(), null);
            if (postTopTree?.frameTree) indexFrames(postTopTree.frameTree);
            ownerMaps.clear();
          }
          while (queue.length && childSpecs.length < FRAMES_MAX && Date.now() <= deadlineAt) {
            const { parent, el } = queue.shift();
            const iframeCheck = parent.classifyNode ? await parent.classifyNode(el, '', false) : null;
            if (!iframeCheck || iframeCheck.marked) continue;
            const { map: ownerMap, capped } = await getOwnerMap(parent.cdpFrameId);
            const frameId = ownerMap.get(el);
            const curInfo = frameId ? frameInfos.get(frameId) : null;
            if (frameId && ours(curInfo)) {
              const pre = preArmedChildren.get(frameId);
              if (!pre || !pre.entry || pre.entry.failed || pre.prevLoaderId !== curInfo?.loaderId || pre.entry.raw !== null) {
                // Withhold any same-origin frame discovered after pre-arming, navigated since pre-arming, or whose pre-arm failed (Round 31 P1-2).
                childSpecs.push({ parent, el, entry: { failed: true } });
                continue;
              }
              const childEntry = pre.entry;
              usedEntries.add(childEntry);
              childEntry.raw = (await withTimeout(cmd('Accessibility.getFullAXTree', { frameId }), deadlineAt - Date.now(), null))?.nodes ?? null;
              await sanitizeEntry(childEntry);
              childSpecs.push({ parent, el, entry: childEntry });
              if (!childEntry.failed && !childEntry.post?.failed && childEntry.cleaned) {
                for (const n of childEntry.cleaned) if (isFrameNode(n)) queue.push({ parent: childEntry, el: n.backendDOMNodeId });
              }
            } else if (capped) {
              childSpecs.push({ parent, el, entry: { failed: true } });
            } else {
              childSpecs.push({ parent, el, entry: null });
            }
          }
          // Unified finalization boundary AFTER all DOM/AX reads finish (Round 16 P1-1, P1-2):
          // 1. Seal and disconnect EVERY used armed open-DOM guard in parallel (draining mutations + revalidating signatures; unused pre-armed entries are cancelled in `finally`).
          await Promise.all(Array.from(usedEntries).map(async (entry) => {
            if (entry.sealed || entry.failed || entry.post?.failed || !entry.token || entry.contextId === null) return;
            const sealedRes = await withTimeout(cmd('Runtime.evaluate', {
              expression: `(${sealTreeGuardInWorld})(${JSON.stringify(entry.token)})`,
              contextId: entry.contextId,
              returnByValue: true,
            }), deadlineAt - Date.now(), null);
            const sealVal = sealedRes && !sealedRes.exceptionDetails ? sealedRes.result?.value : null;
            if (sealVal && sealVal.token === entry.token) {
              entry.sealed = true;
              if (sealVal.ok !== true) {
                entry.failed = true;
                entry.invalidated = sealVal.invalidated === true;
                entry.retryable = sealVal.retryable === true;
                if (entry === topEntry) {
                  lastUnstable = entry.invalidated;
                  lastRetryable = entry.retryable;
                }
              }
            } else {
              entry.failed = true;
              entry.retryable = false;
              if (entry === topEntry) lastRetryable = false;
            }
          }));
          // 2. Finalize and disconnect ALL closed-root guards AFTER open-DOM signature revalidation while closed observers stayed continuously armed.
          await finalizeClosedGuards();
          // 3. Drain in-flight CDP CSS events via an acknowledged FIFO barrier (`CSS.disable`) before evaluating `cssDirty` (Round 18 P2-4).
          const cssDrained = await drainCssBarrier();
          watchingCss = false;
          if (!cssDrained) {
            for (const entry of armedEntries) { entry.failed = true; entry.invalidated = true; entry.retryable = false; }
            lastUnstable = true;
            lastRetryable = false;
          } else {
            for (const entry of armedEntries) {
              if (isFrameCssDirty(entry.cdpFrameId)) {
                entry.failed = true;
                entry.invalidated = true;
                entry.retryable = false;
                if (entry === topEntry) {
                  lastUnstable = true;
                  lastRetryable = false;
                }
              }
            }
          }
          break;
        }
      }
      // On early/retry-exhausted exit: drain the still-armed top tree guard, finalize closed-root guards, and require acknowledged CDP CSS barrier completion so unconfirmed or late CSS mutations revoke retryability (Round 15 P1-1, Round 16 P1-1, Round 18 P2-4).
      if (lastRetryable && topEntry && !topEntry.sealed && topEntry.contextId !== null && topEntry.token) {
        const drainedRes = await withTimeout(cmd('Runtime.evaluate', {
          expression: `(${sealTreeGuardInWorld})(${JSON.stringify(topEntry.token)})`,
          contextId: topEntry.contextId,
          returnByValue: true,
        }), GUARD_CLEANUP_MS, null);
        const drainVal = drainedRes && !drainedRes.exceptionDetails ? drainedRes.result?.value : null;
        if (drainVal && drainVal.token === topEntry.token) {
          topEntry.sealed = true;
          if (drainVal.invalidated === true) lastUnstable = true;
          lastRetryable = drainVal.retryable === true;
        } else {
          lastRetryable = false;
        }
      }
      if (!closedFinished && armedClosedFrames.size > 0) {
        await finalizeClosedGuards();
      }
      if (!cssDrainAttempted) {
        const exitCssDrained = await drainCssBarrier();
        watchingCss = false;
        if (!exitCssDrained || isFrameCssDirty(topEntry?.cdpFrameId)) {
          if (topEntry) { topEntry.failed = true; topEntry.invalidated = true; topEntry.retryable = false; }
          lastUnstable = true;
          lastRetryable = false;
        }
      }
    } finally {
      watchingCss = false;
      const hookIdx = hooks.event.indexOf(onCdpEvent);
      if (hookIdx >= 0) hooks.event.splice(hookIdx, 1);
      if (cssEnabled) {
        await withTimeout(sendForOwner('CSS.disable'), GUARD_CLEANUP_MS, undefined);
        cssEnabled = false;
      }
      if (domEnabled) {
        await withTimeout(sendForOwner('DOM.disable'), GUARD_CLEANUP_MS, undefined);
        domEnabled = false;
      }
      await withTimeout(Promise.all(armedEntries.filter((e) => !e.sealed && e.armAttempted && e.contextId !== null && e.token).map((e) => cmd('Runtime.evaluate', {
        expression: `(${cancelTreeGuardInWorld})(${JSON.stringify(e.token)})`,
        contextId: e.contextId,
        returnByValue: true,
      }).catch(() => undefined))), GUARD_CLEANUP_MS, undefined);
      // Cancel every attempted closed-root guard (timed-out arming, unreached finalization, or partial finalization response) lacking confirmed cleanup (Round 12 P3-5, Round 34 P3-3).
      const uncleanedClosedIds = Array.from(attemptedClosedFrameIds).filter((fid) => !finalizedClosedFrameIds.has(fid));
      if (uncleanedClosedIds.length > 0) {
        await withTimeout(chrome.scripting.executeScript({
          target: { tabId, frameIds: uncleanedClosedIds },
          injectImmediately: true,
          func: cancelClosedRootGuard,
          args: [closedToken],
        }), GUARD_CLEANUP_MS, undefined);
      }
    }
    // Top-level failure empties the tree; child-frame failures are contained to their own `[el, []]` branches (Round 7 P1-2, Round 8 P2-5, Round 39 P2-3).
    const finalTopCssDirty = isFrameCssDirty(topEntry?.cdpFrameId);
    if (finalTopCssDirty || Date.now() > deadlineAt || !topEntry || topEntry.failed || topEntry.post?.failed || !topEntry.cleaned || !topEntry.docToken || !postOkDocTokens.has(topEntry.docToken)) {
      const closedOk = Boolean(topEntry?.docToken && postOkDocTokens.has(topEntry.docToken));
      const unstable = Boolean(finalTopCssDirty || lastUnstable || topEntry?.invalidated || topEntry?.post?.invalidated);
      // Authoritative retryability strictly from the final drained guard state (Round 15 P1-1).
      const retryable = Boolean(!finalTopCssDirty && closedOk && lastRetryable && Date.now() < deadlineAt);
      return unstable
        ? { nodes: [], frames: [], titleRedacted: true, unstable: true, retryable }
        : { nodes: [], frames: [], titleRedacted: true, unavailable: true, retryable: false };
    }
    const validFrames = [];
    const okEntries = new Set([topEntry]);
    for (const spec of childSpecs) {
      if (!okEntries.has(spec.parent)) continue;
      if (!spec.entry) { validFrames.push([spec.el, null]); continue; }
      if (spec.entry.failed || spec.entry.post?.failed || !spec.entry.docToken || !postOkDocTokens.has(spec.entry.docToken)) { validFrames.push([spec.el, []]); continue; }
      okEntries.add(spec.entry);
      validFrames.push([spec.el, spec.entry.cleaned ?? null]);
    }
    const topRoot = topEntry.cleaned.find((n) => ROOT_ROLES.has(n.role?.value));
    const titleRedacted = Boolean(topEntry.post?.rootTitleSecret || (topRoot && topRoot.name === undefined && topEntry.raw?.some((n) => ROOT_ROLES.has(n.role?.value) && n.name !== undefined)));
    return { nodes: topEntry.cleaned, frames: validFrames, titleRedacted };
  };
  const next = hearTreeQueue.then(run, run);
  hearTreeQueue = next.then(() => undefined, () => undefined);
  return next;
}

/** The top document's element that has focus, by number (a frame, where focus is inside one), or null. Read in the walk's own reading world. */
async function focusedNode() {
  const tab = walk;
  if (tab.reader?.loader !== tab.loader) {
    const { executionContextId } = await cmd('Page.createIsolatedWorld', { frameId: tab.mainFrame, worldName: READER });
    tab.reader = { loader: tab.loader, context: executionContextId };
  }
  const { result } = await cmd('Runtime.evaluate', { expression: 'document.activeElement', contextId: tab.reader.context }).catch(() => ({}));
  if (!result?.objectId) return null;
  const id = (await cmd('DOM.describeNode', { objectId: result.objectId }).catch(() => null))?.node?.backendNodeId ?? null;
  await cmd('Runtime.releaseObject', { objectId: result.objectId }).catch(() => undefined);
  return id;
}

/**
 * What the persona typed in, for the walk's end to say (8 Dec ruling, REN-3192): once it ends, the tab is the person's,
 * and a page may save a field's text on its own. Each field's name is read as the walk starts typing in it (never its
 * text), so nothing of the page is read at the end: after Stop, nothing reaches the tab.
 */
function fieldName() {
  // Followed as focus is when a key is checked (`focusHidden`): through open shadow roots and same-origin frames.
  let el = document.activeElement;
  for (;;) {
    if (el && el.shadowRoot && el.shadowRoot.activeElement) { el = el.shadowRoot.activeElement; continue; }
    const tag = String(el?.localName ?? '').toLowerCase();
    if (['iframe', 'frame', 'object', 'embed'].includes(tag)) { let inner = null; try { inner = el.contentDocument; } catch { inner = null; } if (inner && inner.activeElement && inner.activeElement !== inner.body) { el = inner.activeElement; continue; } }
    break;
  }
  if (!el || el === document.body) return null;
  // Only a control that takes text: Space or Enter on a button or a checkbox types nothing, and the end never says it
  // did (Greptile on #1960; a false claim is worse than a miss).
  const tag = String(el.localName ?? '').toLowerCase();
  // Chrome's own reading of the type first: one it doesn't know is a text field (Greptile on #1960).
  const kind = String(el.type ?? el.getAttribute('type') ?? 'text').toLowerCase();
  const TEXT = ['', 'text', 'search', 'email', 'url', 'tel', 'password', 'number', 'date', 'datetime-local', 'month', 'week', 'time'];
  if (!(tag === 'textarea' || el.isContentEditable === true || (tag === 'input' && TEXT.includes(kind)))) return null;
  // A name another element gives it (aria-labelledby) counts as its own label does (Greptile on #1960).
  const byIds = (el.getAttribute('aria-labelledby') || '').split(/\s+/).filter(Boolean).map((id) => el.ownerDocument?.getElementById(id)?.innerText ?? '').join(' ').trim();
  const label = el.getAttribute('aria-label') || byIds || el.labels?.[0]?.innerText || el.getAttribute('placeholder') || el.getAttribute('name') || '';
  return label.trim().replace(/\s+/g, ' ').slice(0, 40);
}
async function markTyped(at) {
  const tab = walk;
  // Paused or taken over already: the page is never read while the person holds the tab (Greptile on #1960).
  if (!tab || fences !== at) return undefined;
  const named = await inLookout(`(${fieldName})()`).catch(() => null);
  // Paused while the name was read: nothing is typed there, so nothing is kept (Greptile on this PR).
  if (fences !== at) return undefined;
  if (typeof named?.value === 'string') (tab.typedIn ??= new Set()).add(named.value);
  return named?.value;
}
function rememberTyped(tab) {
  tab.leftTyped = [...(tab.typedIn ?? [])].slice(0, 4);
  // Focus that moved while text went in may have taken some of it to a field between the first and the last: the end
  // then says there may be more, never that the list is whole (Greptile on #1960).
  tab.leftMaybeMore = tab.typedMaybeMore === true || (tab.typedIn?.size ?? 0) > 4;
}

/** The one picture a walk ever attaches: a plain square, drawn here. Nothing from the person's computer, nothing fetched. */
const PHOTO = { name: 'photo.png', type: 'image/png', side: 192, rgb: [0xb8, 0xc4, 0xd6] };
let photoData = null;
async function plainPhoto() {
  if (photoData) return photoData;
  const { side, rgb } = PHOTO;
  const row = [0, ...Array.from({ length: side }, () => rgb).flat()];
  const raw = new Uint8Array(row.length * side);
  for (let y = 0; y < side; y++) raw.set(row, y * row.length);
  const pixels = new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new CompressionStream('deflate'))).arrayBuffer());
  const header = new Uint8Array(13);
  new DataView(header.buffer).setUint32(0, side);
  new DataView(header.buffer).setUint32(4, side);
  header.set([8, 2, 0, 0, 0], 8); // 8-bit RGB
  const bytes = [Uint8Array.of(137, 80, 78, 71, 13, 10, 26, 10), pngChunk('IHDR', header), pngChunk('IDAT', pixels), pngChunk('IEND', new Uint8Array())];
  let text = '';
  for (const part of bytes) for (const byte of part) text += String.fromCharCode(byte);
  return (photoData = btoa(text));
}

function pngChunk(type, data) {
  const out = new Uint8Array(12 + data.length);
  const view = new DataView(out.buffer);
  view.setUint32(0, data.length);
  for (let i = 0; i < 4; i++) out[4 + i] = type.charCodeAt(i);
  out.set(data, 8);
  let crc = ~0;
  for (const byte of out.subarray(4, 8 + data.length)) {
    crc ^= byte;
    for (let k = 0; k < 8; k++) crc = (crc >>> 1) ^ (0xedb88320 & -(crc & 1));
  }
  view.setUint32(8 + data.length, ~crc >>> 0);
  return out;
}

/**
 * Runs in the page: gives the picture to what is at (x, y). A file field, or the label of one, takes it as if picked;
 * else a drop area that accepts a drag takes it as if dropped. 'picker', 'drop', or null when nothing there takes a file.
 */
function attach(x, y, data, name, type) {
  const at = document.elementFromPoint(x, y);
  if (!at) return null;
  const file = new File([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], name, { type });
  const files = () => { const dt = new DataTransfer(); dt.items.add(file); return dt; };
  const label = at.closest('label');
  const field = [at, label?.control, label?.querySelector('input[type=file]')].find((el) => el instanceof HTMLInputElement && el.type === 'file' && !el.disabled);
  if (field) {
    field.files = files().files;
    field.dispatchEvent(new Event('input', { bubbles: true }));
    field.dispatchEvent(new Event('change', { bubbles: true }));
    return 'picker';
  }
  // A drop area says so by cancelling dragover (the HTML drag model). Only the box at the point, up to body's child,
  // counts: a page that cancels it on the document or body would make every point look like one.
  let box = at;
  while (box.parentElement && box.parentElement !== document.body) box = box.parentElement;
  if (box.parentElement !== document.body) return null;
  const dt = files();
  const drag = (kind) => {
    const e = new DragEvent(kind, { bubbles: true, cancelable: true, dataTransfer: dt, clientX: x, clientY: y });
    // Uncancelled on the way into the box, cancelled on the way out; or stopped inside it, so cancelled there.
    let before, after;
    const into = () => { before = e.defaultPrevented; };
    const out = () => { after = e.defaultPrevented; };
    box.addEventListener(kind, into, true);
    box.addEventListener(kind, out);
    at.dispatchEvent(e);
    box.removeEventListener(kind, into, true);
    box.removeEventListener(kind, out);
    return before === false && (after ?? e.defaultPrevented);
  };
  // One that does not cancel it is never dropped on, so no handler further out takes a file this says it did not give.
  const wanted = [drag('dragenter'), drag('dragover')].some(Boolean);
  if (!wanted) { drag('dragleave'); return null; }
  drag('drop');
  return 'drop';
}

/** The keys a press may name (the engine's `normalizeKey`), as the protocol wants them. */
const KEYS = {
  Enter: { code: 'Enter', vk: 13, text: '\r' },
  Tab: { code: 'Tab', vk: 9 },
  'Shift+Tab': { key: 'Tab', code: 'Tab', vk: 9, modifiers: 8 },
  Escape: { code: 'Escape', vk: 27 },
  Backspace: { code: 'Backspace', vk: 8 },
  Delete: { code: 'Delete', vk: 46 },
  Space: { key: ' ', code: 'Space', vk: 32, text: ' ' },
  Home: { code: 'Home', vk: 36 },
  End: { code: 'End', vk: 35 },
  PageUp: { code: 'PageUp', vk: 33 },
  PageDown: { code: 'PageDown', vk: 34 },
  ArrowLeft: { code: 'ArrowLeft', vk: 37 },
  ArrowUp: { code: 'ArrowUp', vk: 38 },
  ArrowRight: { code: 'ArrowRight', vk: 39 },
  ArrowDown: { code: 'ArrowDown', vk: 40 },
};

function keyOf(name) {
  const named = KEYS[name];
  if (named) return { key: named.key ?? name, code: named.code, windowsVirtualKeyCode: named.vk, ...(named.text ? { text: named.text } : {}), ...(named.modifiers ? { modifiers: named.modifiers } : {}) };
  if ([...name].length !== 1) throw fail('Error', `Unknown key: "${name}"`);
  const upper = name.toUpperCase();
  const code = /^[A-Z]$/.test(upper) ? `Key${upper}` : /^[0-9]$/.test(name) ? `Digit${name}` : undefined;
  return { key: name, text: name, ...(code ? { code, windowsVirtualKeyCode: upper.charCodeAt(0) } : {}) };
}

/** What typing must never reach, by what has focus (signin.js `lookInPage`). */
const UNTYPABLE = { password: 'a password field', card: 'a payment card field', code: 'a one-time code field', frame: 'a frame on another origin' };

/** Keys that change a field's text with none of their own. */
const EDITS = new Set(['Backspace', 'Delete']);
/** Keys that only move focus or close something: no text goes in and none comes out, so they leave any field, or a frame on another origin. */
const MOVES = new Set(['Tab', 'Shift+Tab', 'Escape']);

/** Throws `NotAllowed` unless a key may go where focus is now (a press names its `key`). A page that cannot be read is not typed into. */
async function typable(key) {
  const seen = await look();
  if (!seen) throw fail('NotAllowed', 'a journey types only where it can see the focus');
  if (seen.focus && !MOVES.has(key)) throw fail('NotAllowed', `a journey does not type into ${UNTYPABLE[seen.focus] ?? 'this field'}`);
  // Behind a closed shadow root, or in a frame on another site now, focus can't be seen: only keys that leave it
  // (cross-model floor read on #1948). Not for the person's own agent, trusted at the agent (REN-2053).
  if (!MOVES.has(key) && !walk.agent && (await focusHidden())) throw fail('NotAllowed', 'a journey types only where it can see the focus');
}

async function press(name) {
  const key = keyOf(name);
  await cmd('Input.dispatchKeyEvent', { type: key.text ? 'keyDown' : 'rawKeyDown', ...key });
  await cmd('Input.dispatchKeyEvent', { type: 'keyUp', key: key.key, ...(key.code ? { code: key.code, windowsVirtualKeyCode: key.windowsVirtualKeyCode } : {}), ...(key.modifiers ? { modifiers: key.modifiers } : {}) });
}

/**
 * `open` for a walk of the person's own tab: the debugger goes on the tab the account worker named, where it is now. It must still
 * be on the site it was on when the walk was started. No tab is opened, none is closed, and it does not move.
 */
async function adopt(name, allow, free, named, signInPage) {
  const { tabId, site, device } = adopted;
  const me = { stopped: false };
  opening = me;
  const still = () => { if (me.stopped) throw fail('Stopped', 'the journey ended before its tab opened'); };
  let attached = false;
  let grouped = false;
  try {
    const tab = await chrome.tabs.get(tabId).catch(() => null);
    if (!tab || webOrigin(tab.url) !== site || !onSite(tab.url, [site])) throw fail('NotAllowed', 'the tab moved off the site it was started on');
    let group = { id: tab.groupId };
    if (tab.groupId === -1) {
      try {
        const id = await chrome.tabs.group({ tabIds: [tabId], createProperties: { windowId: tab.windowId } });
        grouped = true;
        await chrome.tabGroups.update(id, { title: COPY.tabGroup(name), color: 'purple' });
        group = { id, title: (await chrome.tabGroups.get(id)).title };
      } catch (err) {
        group = { error: String(err?.message ?? err) };
      }
    }
    still();
    await chrome.debugger.attach({ tabId }, '1.3');
    attached = true;
    still();
    // `writable`: where the walk may change things, the start alone. `allowed` grows with each Yes; `refused` with each No.
    const writable = [...new Set([site, ...allowedFor(allow)])];
    walk = { tabId, name, url: tab.url, origin: site, allowed: [...writable], writable, free: free === true, named: named === true, signInPage: signInPage === true, refused: new Set(), sites: 0, questions: 0, lastInputAt: -Infinity, adopted: true, grouped, mainFrame: undefined, loader: undefined, inflight: new Map(), quietSince: Date.now(), statuses: new Map(), watchers: new Set(), extContexts: new Map(), mouse: { x: 0, y: 0, down: false } };
    await cmd('Page.enable');
    await watchNetwork();
    await cmd('Page.setLifecycleEventsEnabled', { enabled: true });
    const { frameTree } = await cmd('Page.getFrameTree');
    walk.mainFrame = frameTree.frame.id;
    walk.loader = frameTree.frame.loaderId;
    // Frames the person's tab already has: their hosts held from the start, before the rules go up (cross-model read).
    noteFrames(walk, frameTree);
    // The person's history before the walk is theirs: going back never reaches it.
    walk.firstIndex = (await cmd('Page.getNavigationHistory')).currentIndex ?? 0;
    await arm(cmd);
    // Where the tab is now, with the hold on: it may have moved since it was looked at before the debugger came (cross-model
    // read). Off its site, or on a page of ours, the walk doesn't start.
    const now = (await cmd('Page.getFrameTree')).frameTree.frame;
    const at = now.url + (now.urlFragment ?? '');
    if (!onSite(at, [site]) || isOwnPage(at)) throw fail('NotAllowed', 'the tab moved off the site it was started on');
    walk.url = at;
    await sizeTo(device);
    // Guarded before the reload a phone or tablet size calls for: what that reload starts meets the network rules, and
    // frames already running are guarded first (cross-model read).
    for (const hook of hooks.opened) { still(); await hook(walk); }
    await guardReady();
    still();
    if (Object.hasOwn(DEVICES, device ?? '')) await reloadSized();
    still();
    return { value: { tabId, group, before: { width: tab.width, height: tab.height } } };
  } catch (err) {
    // A walk that could not be guarded, or was stopped, does not start; the tab is left as it was.
    if (walk?.tabId === tabId) { await unsize(walk); walk = null; }
    if (attached) await chrome.debugger.detach({ tabId }).catch(() => undefined);
    if (grouped) await chrome.tabs.ungroup(tabId).catch(() => undefined);
    throw err;
  } finally {
    if (opening === me) opening = null;
  }
}

/** The tab's scroll and layout viewport in CSS px; with `layout`, refused at a pinch zoom (a layout view draws the layout viewport whole, at the picture's scale). */
async function viewportAt(layout) {
  const { cssLayoutViewport: l, cssVisualViewport: v } = await cmd('Page.getLayoutMetrics');
  if (layout && v && (Math.abs((v.scale ?? 1) - 1) > 0.01 || Math.abs(v.offsetX ?? 0) > 1 || Math.abs(v.offsetY ?? 0) > 1)) throw fail('Error', 'The page is zoomed in. Views need it at its own size.');
  return { x: l.pageX, y: l.pageY, w: l.clientWidth, h: l.clientHeight };
}
const sameViewport = (a, b) => !!a && !!b && ['x', 'y', 'w', 'h'].every((k) => Math.abs(Number(a[k]) - Number(b[k])) <= 1);

/** A page past the capture's caps (30,000 elements, 48 MB), or one that didn't answer. */
const UNMEASURED = 'Couldn’t measure this page.';

export const ops = {
  // The tab is this walk's own, opened empty: the guard is on it before it asks for anything.
  // `free`: its writes are not held; an older server never says it, so its walks are held as ever.
  // `helpers`: the server names this extension's own page helpers (`page-helpers.js`) and sends no code; an older
  // server never says it, and sends a function's source as ever.
  // `signInPage`: the server takes the one still of a sign-in page (`sign-in-page`); an older one never says it, and gets none.
  // `[AGENT]`: the person's own agent drives (agent.js), not a server: it is asked nothing before a submit (control.js).
  async open(req) {
    const { url, name, allow, helpers: named, signInPage } = req;
    const agent = req[AGENT] === true;
    // A journey the person's agent started (never the person's own agent driving, agent.js): its writes are held
    // whatever the server says.
    const held = strict && !agent;
    const free = held ? false : req.free;
    if (walk || opening) throw fail('NotSupported', 'an outing has one tab');
    if (adopted && !agent) return adopt(name, allow, free, named, signInPage);
    // Its first tab opens only at the start it was taken on for, and it goes only to the sites it was taken on for: no
    // other port on this machine, nothing the server adds.
    if (held && webOrigin(url) !== granted[0]) throw fail('NotAllowed', 'a journey your agent started opens only where it was started');
    // Held to open's own list as any walk is (`allowedFor`): its start, and of the rest only what that list keeps (Greptile on #1932).
    const site = held ? { origin: granted[0], allowed: [...new Set([granted[0], ...allowedFor(allow)])] } : admit(url, agent ? allow : allowedFor(allow), agent);
    const me = { stopped: false };
    opening = me;
    // Stopped or let go at any point from here: the walk never starts, and the tab made for it goes.
    const still = () => { if (me.stopped) throw fail('Stopped', 'the journey ended before its tab opened'); };
    let tab = null;
    try {
      // In the hand-off's window if it is still there, else wherever Chrome puts a new tab.
      tab = await chrome.tabs.create({ url: 'about:blank', active: true, ...(home === null ? {} : { windowId: home }) }).catch(() => chrome.tabs.create({ url: 'about:blank', active: true }));
      still();
      let group;
      try {
        // In the tab's own window: left to itself, a new group lands in whichever window was last in front, and takes the tab with it.
        const id = await chrome.tabs.group({ tabIds: [tab.id], createProperties: { windowId: tab.windowId } });
        await chrome.tabGroups.update(id, { title: COPY.tabGroup(name), color: 'purple' });
        group = { id, title: (await chrome.tabGroups.get(id)).title };
      } catch (err) {
        group = { error: String(err?.message ?? err) };
      }
      const before = await chrome.tabs.get(tab.id);
      still();
      await chrome.debugger.attach({ tabId: tab.id }, '1.3');
      still();
      walk = { tabId: tab.id, name, url: 'about:blank', origin: site.origin, allowed: site.allowed, writable: site.allowed, free: free === true, agent, strict: held, named: named === true, signInPage: signInPage === true, mainFrame: undefined, loader: undefined, inflight: new Map(), quietSince: Date.now(), statuses: new Map(), watchers: new Set(), extContexts: new Map(), mouse: { x: 0, y: 0, down: false } };
      await cmd('Page.enable');
      await watchNetwork();
      await cmd('Page.setLifecycleEventsEnabled', { enabled: true });
      const { frameTree } = await cmd('Page.getFrameTree');
      walk.mainFrame = frameTree.frame.id;
      walk.loader = frameTree.frame.loaderId;
      await arm(cmd);
      for (const hook of hooks.opened) { still(); await hook(walk); }
      // Until the page has answered, or for a few seconds: a `goto` that follows at once then starts from a tab at
      // rest, not across a navigation still under way. A page that did not load is the engine's to find, with its own patience.
      await within(cmd('Page.navigate', { url }), OPEN_MS, 'slow').catch(() => undefined);
      still();
      if (terminal !== null) await chrome.tabs.remove(terminal).catch(() => undefined);
      return { value: { tabId: tab.id, group, before: { width: before.width, height: before.height } } };
    } catch (err) {
      // A walk that could not be guarded, or was stopped, does not start, and leaves no tab behind.
      if (tab) {
        if (walk?.tabId === tab.id) walk = null;
        await chrome.debugger.detach({ tabId: tab.id }).catch(() => undefined);
        await chrome.tabs.remove(tab.id).catch(() => undefined);
      }
      throw err;
    } finally {
      if (opening === me) opening = null;
    }
  },

  async goto({ url, waitUntil, timeout }) {
    // Never a question: only a click of the walk's own reaches a new site.
    if (!stillHome(url, walk.allowed, walk.agent)) {
      say({ event: 'blocked', what: 'navigation', url: String(url).slice(0, 500) });
      throw fail('NotAllowed', `a journey stays on ${walk.origin}`);
    }
    const want = waitUntil === 'domcontentloaded' ? 'DOMContentLoaded' : 'load';
    const started = Date.now();
    const page = watch();
    try {
      const sent = await within(cmd('Page.navigate', { url }), timeout, navigationTimeout(timeout));
      // The address was on the site and something it led to was not: refused by name, not as a load that failed.
      if (sent.errorText && page.saw((e) => e.kind === 'refused')) throw fail('NotAllowed', `a journey stays on ${walk.origin}`);
      if (sent.errorText) throw fail('Error', `${sent.errorText} at ${url}`);
      // The same document (a fragment): nothing loads.
      if (!sent.loaderId) return { value: { status: null } };
      // A page that sends itself on by script (`location.replace` in its head) never loads: the document that replaced
      // it in the main frame does. Only one that came after ours; one off the site never commits (the guard).
      const ours = new Set([sent.loaderId]);
      let committed = false;
      let loaded = sent.loaderId;
      await page.wait((e) => {
        if (e.kind === 'navigated' && committed) ours.add(e.loaderId);
        if (e.kind === 'navigated' && e.loaderId === sent.loaderId) committed = true;
        if (e.kind !== 'lifecycle' || e.name !== want || !ours.has(e.loaderId)) return false;
        loaded = e.loaderId;
        return true;
      }, Math.max(1, timeout - (Date.now() - started)), navigationTimeout(timeout));
      if (waitUntil === 'networkidle0') await idle(500, Math.max(1, timeout - (Date.now() - started))).catch(() => { throw fail('TimeoutError', navigationTimeout(timeout)); });
      return { value: { status: walk.statuses.get(loaded) ?? walk.statuses.get(sent.loaderId) ?? null } };
    } finally {
      page.stop();
    }
  },

  async goBack({ waitUntil, timeout }) {
    const want = waitUntil === 'domcontentloaded' ? 'DOMContentLoaded' : 'load';
    const history = await cmd('Page.getNavigationHistory');
    const tab = walk;
    // On the person's own tab, back stays within the walk: never to a page from before it, nor to a site it may not be on.
    if (tab.adopted && (history.currentIndex - 1 < tab.firstIndex || !onSite(history.entries[history.currentIndex - 1]?.url, tab.allowed))) throw fail('NotAllowed', 'back would leave the sites this journey may be on');
    if (history.currentIndex < 1) return { value: null };
    const page = watch();
    tab.goingBack = true;
    try {
      let navigated = false;
      await cmd('Page.navigateToHistoryEntry', { entryId: history.entries[history.currentIndex - 1].id });
      // A page kept whole in the back/forward cache comes back with no load; one in the same document, with no navigation.
      await page.wait((e) => {
        if (e.kind === 'within') return true;
        if (e.kind === 'navigated') { navigated = true; return e.type === 'BackForwardCacheRestore'; }
        return navigated && e.kind === 'lifecycle' && e.name === want;
      }, timeout, navigationTimeout(timeout));
      return { value: { status: walk.statuses.get(walk.loader) ?? null } };
    } finally {
      tab.goingBack = false;
      page.stop();
    }
  },

  async url() {
    const { frameTree } = await cmd('Page.getFrameTree');
    setUrl(frameTree.frame.url + (frameTree.frame.urlFragment ?? ''));
    return { value: walk.url };
  },

  // In the server's own world (`READER`), made once a document, so what one read leaves (a listener) the next can find.
  async evaluate(req) {
    const tab = walk;
    if (!tab) throw fail('OutingClosed', 'no tab is open');
    const at = fences;
    const source = await serverExpression(req);
    const run = async () => {
      let world = {};
      // A helper names its world; an older server's code is matched for the consent rules' mark.
      if (req.helper !== undefined ? !pageWorld.includes(req.helper) : !PAGE_WORLD.test(source)) {
        if (tab.reader?.loader !== tab.loader) {
          const { executionContextId } = await cmd('Page.createIsolatedWorld', { frameId: tab.mainFrame, worldName: READER });
          tab.reader = { loader: tab.loader, context: executionContextId };
        }
        world = { contextId: tab.reader.context };
      }
      return cmd('Runtime.evaluate', { expression: source, returnByValue: true, awaitPromise: true, userGesture: true, ...world });
    };
    let answer;
    try {
      answer = await run();
    } catch (err) {
      // Its world went with its document before the script started: made again, once. Never a script the page left
      // mid-way ("Execution context was destroyed"): the server reads that as the page having moved on.
      if (!tab.reader || !/Cannot find context/i.test(err.message)) throw err;
      tab.reader = null;
      answer = await run();
    }
    const { result, exceptionDetails } = answer;
    if (exceptionDetails) throw fail('Error', String(exceptionDetails.exception?.description ?? exceptionDetails.text).slice(0, 500));
    // The page helper that fills a field leaves it focused: its name is kept for the end, as typing's is (Greptile on #1960).
    if (req.helper === 'typeInto' && result.value) await markTyped(at);
    return result.unserializableValue ? { unserializable: result.unserializableValue } : { value: result.value };
  },

  // In the page's own world, as the server's own browser runs them (its system face, its consent rules).
  async evaluateOnNewDocument(req) {
    const source = await serverExpression(req, true);
    const tab = walk;
    const seals = tab.seals;
    const added = await cmd('Page.addScriptToEvaluateOnNewDocument', { source });
    // A sign-in pause that landed meanwhile has the tab without it (`seal`); the op is asked again after Continue.
    if (tab.withdrawn || tab.seals !== seals) {
      if (added?.identifier) takeOff(tab, added.identifier);
      throw fail('Paused', 'the journey was paused before this was done');
    }
    // Kept to take off at a sign-in (`seal`), and for a debugger that has to come back (`rearm`).
    (tab.newDocument ??= []).push({ source, identifier: added?.identifier });
    return { value: added };
  },

  async setViewport({ width, height, deviceScaleFactor, mobile }) {
    // The person's own tab keeps its size, or the width picked in the panel (`sizeTo`).
    if (walk.adopted) return {};
    // At the screen's own density, as a phone or tablet is (`DEVICES`); its pictures are drawn at the density asked for.
    const metrics = { width, height, deviceScaleFactor: 0, mobile };
    await cmd('Emulation.setDeviceMetricsOverride', metrics);
    walk.viewport = { width, height, scale: deviceScaleFactor || 1 };
    walk.metrics = metrics;
    return {};
  },

  // Page.captureScreenshot alone: no Page.bringToFront, so the person's own tab stays in front.
  //
  // Never with Chrome's own `clip`: Chrome lays the tab out again around a clip for the moment of the picture, which
  // the person saw as a flash. The viewport is taken whole and the clip (page coordinates) cut from it here; what lies
  // beyond the viewport is blank, as Chrome's own clip of it is.
  //
  // With `plain`, the picture as taken is sent beside one the persona's sight drew (`seenAs`): the same capture under the
  // same cover, for a page that shows the screen as it is. None where nothing was drawn.
  async screenshot({ format, quality, clip, plain, at }) {
    // Its secret fields covered for the picture alone (`cover`), until it is back: a page that could not be, tried
    // twice, is not pictured.
    let data;
    stills += 1;
    try {
      for (let tries = 0; ; tries++) {
        const covered = await cover(true);
        if (Date.now() < covered) {
          // With `at` (the agent's views), where the page was just before the capture and just after, under the cover.
          const before = at ? await viewportAt(at.layout) : null;
          ({ data } = await cmd('Page.captureScreenshot', { format, ...(quality === undefined ? {} : { quality }), captureBeyondViewport: false }));
          if (at) at.where = sameViewport(before, await viewportAt(at.layout)) ? before : null;
          if (Date.now() < covered) break;
        }
        if (tries) throw fail('NotAllowed', 'a page whose secret fields could not be covered is not pictured');
        await sleep(COVER_RETRY_MS);
      }
    } finally {
      stills -= 1;
      if (!stills && !walk?.film) await cover(false);
    }
    const size = stillSize(walk);
    const seen = async (taken) => {
      const drawn = await seenAs(taken, format, quality);
      return { value: { data: drawn, ...(plain === true && drawn !== taken ? { plain: taken } : {}) } };
    };
    if (!clip && !size) return seen(data);
    let shot;
    if (clip) {
      const { cssVisualViewport: css, visualViewport: device } = await cmd('Page.getLayoutMetrics');
      // Pixels a CSS pixel: the density asked for on an emulated tab, the screen's on the person's own.
      const scale = size ? size.scale : device.clientWidth / (css.clientWidth * (css.scale || 1));
      const from = { x: (clip.x - css.pageX) / css.clientWidth, y: (clip.y - css.pageY) / css.clientHeight, width: clip.width / css.clientWidth, height: clip.height / css.clientHeight };
      shot = await smaller(data, Math.round(clip.width * scale), Math.round(clip.height * scale), format, quality ?? 100, { from });
    } else {
      shot = await smaller(data, size.width, size.height, format, quality ?? 100, { keep: true });
    }
    return seen(shot);
  },

  // The detector's reads of the walk's own tab for the person's own agent (REN-2053 `browser_look align` and `view`),
  // by the service worker (`impeccableLooks`): a look like any, so behind the pause's barrier and the same page checks
  // (control.js `LOOKING`). A view is drawn over this op's own covered picture, and a layout view only where the page's
  // capture is of the same screen.
  async measure({ what, view }) {
    const looks = globalThis.impeccableLooks;
    // The person's own agent's alone: a journey's server never asks it.
    if (!looks || walk?.agent !== true) throw fail('NotSupported', 'measure is the person’s own agent’s');
    const tabId = walk.tabId;
    if (what === 'align') {
      const measured = await looks.align(tabId).catch(() => null);
      if (!measured?.ok) throw fail('Error', UNMEASURED);
      return { value: measured.measurement };
    }
    // Where the picture was taken, read around the capture itself (`screenshot` `at`).
    const layout = ['guides', 'boxes', 'gaps'].includes(String(view));
    const moved = () => fail('Error', 'The page moved while it was measured. Look again once it is still.');
    const at = { layout };
    const { value: { data } } = await screenshotOnce({ format: 'png', at });
    if (!at.where) throw moved();
    const drawn = await looks.view(tabId, String(view), `data:image/png;base64,${data}`).catch(() => null);
    if (!drawn?.ok) throw fail('Error', UNMEASURED);
    // A layout view only over a capture of that same screen. What changed without moving (a list that grew in place)
    // is drawn as the capture found it.
    if (layout && !sameViewport(drawn.at, at.where)) throw moved();
    return { value: { data: drawn.data } };
  },

  // Never while a film's picture is being taken (`pointer`).
  async mouse({ action, x, y, dx, dy }) {
    const at = fences;
    return pointer(async () => {
      const m = walk.mouse;
      // The persona's hand never reaches into a frame on another site (REN-3192), not by a move, a wheel, a press or a
      // release: each point is checked before anything is sent there, by Chrome's own hit test, so a closed shadow root
      // or a scaled frame hides nothing. One it can't answer is refused. The person's own agent is trusted at the agent
      // (REN-2053), as the origin boundary leaves it be (net-hold.js).
      const onOwnSite = async (px, py) => {
        if (walk.agent) return null;
        const hit = await frameAt(px, py).catch(() => ({ off: 'null' }));
        if (hit.off !== null) throw fail('NotAllowed', 'a journey never reaches into a frame on another site');
        // Paused or taken over while Chrome hit-tested: nothing more of this goes to the page.
        overtaken(at);
        return hit.node;
      };
      // A wheel turned where the pointer is: the page scrolls as it would for a person.
      if (action === 'wheel') {
        const [wx, wy] = Number.isFinite(x) && Number.isFinite(y) ? [x, y] : [m.x, m.y];
        await onOwnSite(wx, wy);
        [m.x, m.y] = [wx, wy];
        await cmd('Input.dispatchMouseEvent', { type: 'mouseWheel', x: m.x, y: m.y, deltaX: Number(dx) || 0, deltaY: Number(dy) || 0 });
        return {};
      }
      let aimed;
      if (action === 'move' || action === 'click') {
        aimed = await onOwnSite(x, y);
        m.x = x;
        m.y = y;
        await cmd('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: m.down ? 'left' : 'none', buttons: m.down ? 1 : 0 });
      }
      // A native list is focused, never opened (`focusListAt`).
      if (action === 'click' && (await inLookout(`(${focusListAt})(${Number(x)}, ${Number(y)})`))?.value === true) return {};
      if (action === 'down' || action === 'click') {
        // Checked again just before the press: what the page moved under the pointer since is not pressed. Chrome gives no
        // way to check and press as one, so the network boundary is what holds a frame that slips in between (net-hold.js).
        const under = await onOwnSite(m.x, m.y);
        if (aimed !== undefined && under !== aimed) throw fail('NotAllowed', 'what was under the pointer changed');
        overtaken(at);
        m.down = true;
        walk.lastInputAt = Date.now();
        await cmd('Input.dispatchMouseEvent', { type: 'mousePressed', x: m.x, y: m.y, button: 'left', buttons: 1, clickCount: 1 });
      }
      if (action === 'up' || action === 'click') {
        if (action === 'up') {
          try {
            await onOwnSite(m.x, m.y);
          } catch (err) {
            // Refused where the pointer is now (or paused meanwhile): the press is cancelled, never finished, so no drag is
            // left held down and nothing is clicked. Measured on Chrome for Testing 158: a release with no button fires
            // neither mouseup nor click, and the next move holds no button (Greptile on #1932).
            if (m.down) {
              m.down = false;
              await cmd('Input.dispatchMouseEvent', { type: 'mouseReleased', x: m.x, y: m.y, button: 'none', buttons: 0, clickCount: 0 }).catch(() => undefined);
            }
            throw err;
          }
        }
        // A button pressed is let go of whatever came meanwhile: a pause never leaves it held down.
        m.down = false;
        await cmd('Input.dispatchMouseEvent', { type: 'mouseReleased', x: m.x, y: m.y, button: 'left', buttons: 0, clickCount: 1 });
      }
      return {};
    });
  },

  // Every key is checked first: none reaches a password, card or one-time-code field, or a frame on another origin, but
  // Tab, Shift+Tab and Escape, which only leave it.
  async keyboard({ action, key, text }) {
    const at = fences;
    walk.lastInputAt = Date.now();
    if (action === 'press') {
      await typable(String(key));
      // Any key that puts text in (Space, Enter, one character however many code units) or takes it out (Greptile on #1960).
      if (EDITS.has(String(key)) || (() => { try { return Boolean(keyOf(String(key)).text); } catch { return false; } })()) await markTyped(at);
      // Paused or taken over while the field's name was read: the key goes nowhere (Greptile on this PR).
      overtaken(at);
      // On a focused native list, its choice steps (`stepList`); on another site, where the walk only looks, it stays.
      const listed = await inLookout(`(${stepList})(${JSON.stringify(String(key))}, ${!lookOnly()})`);
      if (listed?.value !== true) await press(key);
    } else {
      let first;
      for (const [i, ch] of [...text].entries()) {
        if (lookOnly()) throw fail('NotAllowed', 'on another site a journey only looks');
        await typable();
        if (i === 0) first = await markTyped(at);
        overtaken(at);
        if (ch === '\n' || ch === '\r') await press('Enter');
        // One code point a key where it has one; anything else is put in as text, as an input method would.
        else if (ch.length === 1 && ch >= ' ' && ch <= '~') await press(ch === ' ' ? 'Space' : ch);
        else await cmd('Input.insertText', { text: ch });
      }
      // Where focus ended up: a page that moves it as text arrives (a date in parts) took some of it elsewhere.
      if (text.length > 1) {
        const last = await markTyped(at);
        if (last !== undefined && last !== first && walk) walk.typedMaybeMore = true;
      }
    }
    return {};
  },

  // Only where: the picture is always the one drawn here (PHOTO), never a name, path or address from anyone.
  async upload({ x, y }) {
    const at = fences;
    if (lookOnly()) throw fail('NotAllowed', 'on another site a journey only looks');
    const data = await plainPhoto();
    overtaken(at);
    walk.lastInputAt = Date.now();
    // In a world of our own: the page sees the file and its events, never the code that made them.
    const { executionContextId } = await cmd('Page.createIsolatedWorld', { frameId: walk.mainFrame, worldName: 'impeccable-walk-upload' });
    // Looked at again after the wait, as a click looks before its press: a pause or another site meanwhile gives nothing.
    if (lookOnly()) throw fail('NotAllowed', 'on another site a journey only looks');
    overtaken(at);
    const { result, exceptionDetails } = await cmd('Runtime.evaluate', { expression: expression({ fn: String(attach), args: [Number(x), Number(y), data, PHOTO.name, PHOTO.type] }), contextId: executionContextId, returnByValue: true, userGesture: true });
    if (exceptionDetails || !result?.value) throw fail('NotFound', 'nothing there takes a file');
    return { value: result.value };
  },

  // Fixed reads at a point, in the walk's own world: the element's computed styles, or its ink edges (inspect.js).
  async inspect({ what, x, y }) {
    const read = INSPECTS[what];
    if (!read) throw fail('NotSupported', `inspect has no ${String(what).slice(0, 40)}`);
    if (!Number.isFinite(x) || !Number.isFinite(y)) throw fail('Error', 'inspect needs a point');
    return { value: (await inLookout(`(${read})(${x}, ${y})`))?.value ?? null };
  },

  async waitForNetworkIdle({ idleTime, timeout }) {
    await idle(idleTime, timeout);
    return {};
  },

  // A screen reader's reads, on this tab only and by number: never a protocol method or code from the server.
  async hear({ what, node }) {
    if (what === 'tree') return { value: await hearTree() };
    if (what === 'focused') return { value: await focusedNode() };
    if (!Number.isInteger(node) || node <= 0) throw fail('Error', 'hear needs a node by its number');
    if (what === 'box') return { value: (await cmd('DOM.getBoxModel', { backendNodeId: node }).catch(() => null))?.model?.border ?? null };
    if (what === 'show') await cmd('DOM.scrollIntoViewIfNeeded', { backendNodeId: node });
    else if (what === 'focus') await cmd('DOM.focus', { backendNodeId: node });
    else throw fail('NotSupported', `hear has no ${String(what).slice(0, 40)}`);
    return {};
  },

  // Filming a wait (the server asks in the protocol's own words, and hears its frames in them).
  async cdp({ method, params }) {
    if (!CDP_METHODS.has(method)) throw fail('NotAllowed', `${method} is not passed to the tab`);
    if (method === 'Page.startScreencast' && walk.adopted) throw fail('NotSupported', 'a journey of your own tab takes stills only');
    if (method === 'Page.startScreencast') await roll(params ?? {});
    else if (method === 'Page.stopScreencast') await cut();
    // An acknowledgement asks for the next frame of Chrome's own screencast; these frames wait for none.
    return { value: {} };
  },

  async tab() {
    if (!walk) throw fail('OutingClosed', 'no tab is open');
    const tab = await chrome.tabs.get(walk.tabId);
    const win = await chrome.windows.get(tab.windowId);
    return { value: { active: tab.active, width: tab.width, height: tab.height, groupId: tab.groupId, window: { focused: win.focused, state: win.state, width: win.width, height: win.height } } };
  },

  // Opens or closes the tab's writes: the server opens them only around a deed fixed code approved.
  // A close, at once and whoever drives; an open only while walking (control.js), at once, and never queued.
  async writes({ open }) {
    if (open !== true) shutWrites();
    else if (walk) walk.writesOpen = true;
    else throw fail('OutingClosed', 'no tab is open');
    // Open only once nothing else holds them either: the deed comes next.
    restoring = heldMayChange();
    await restoring;
    return {};
  },

  // The debugger leaves; the tab stays as the walk left it.
  async close() {
    stopOpening();
    const tab = walk;
    if (tab) rememberTyped(tab);
    if (tab) tab.ending = true;
    if (tab) for (const hook of hooks.closing) { try { await hook(tab); } catch { /* the tab may be gone */ } }
    walk = null;
    if (tab) {
      await unsize(tab);
      await unhook(tab);
      await chrome.debugger.detach({ tabId: tab.tabId }).catch(() => undefined);
      await letGo(tab, 'closed');
      if (terminal !== null && !tab.adopted) await chrome.tabs.remove(tab.tabId).catch(() => undefined);
    }
    return tab ? { writes: writesOf(tab) } : {};
  },
};
/** The screenshot op as defined here, before control.js wraps every op: `measure` is already behind the barrier. */
const screenshotOnce = ops.screenshot;

// No op names where it acts: the walked tab, and nowhere else (guard.js).
for (const [name, run] of Object.entries(ops)) ops[name] = (req = {}) => { onlyThisTab(req); return run(req); };

