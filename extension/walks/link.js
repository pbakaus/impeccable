// How a walk gets here and stays connected. A hand-off (handoff.js) names the socket and carries a ticket, which
// goes to the server beside the socket's subprotocol. The ticket is kept in memory only (chrome.storage.session).
//
// THE RULE FOR CONNECTING AGAIN
//
// A ticket opens one socket, once (the server's sign-in for walks): the server spends it as it admits the
// socket, and a second socket on it is not there. So:
//   - A socket that never opened may be tried again on the same ticket, a few times: nothing was spent.
//   - Once a socket has opened, its ticket is spent, and it is marked so here, where a worker that starts again can
//     read it. Connecting again then needs a new ticket, and only our own outing page can give one: the worker
//     reloads the tab the hand-off came from, the page hands over a fresh block for the same outing, and the worker
//     connects on that. At most REFRESHES times a walk; after that the walk is called failed.
//   - Only while the walk still waits for its tab. Once the debugger is on a tab, a lost socket is a lost walk: the
//     server's engine has no way back to where it was.
//
// A worker with no debugger attached is ended by Chrome after 30 s in which nothing reached it. While a walk waits
// for its tab the hub's keep-alive is what reaches it, every 20 s, over the open socket. If the worker is ended
// anyway, nothing of its own wakes it: the outing page's content script holds a port to it, sees the port drop, and
// opens another, which starts the worker; it finds its ticket spent and asks the page for a fresh one.
import { BUILD } from '../shared/build.js';
import { command, rearm, withdrawJourney } from './control.js';
import { DEVICES, adoptIn, grant, openIn, watchedFromTerminal } from './driver.js';
import { SIGHTS } from './sight.js';
import { openTabPanel } from './toolbar.js';
import { CARD_SIGHTS, isOutingPage, readAgentHandoff, readHandoff, readStartedHandoff } from './handoff.js';
import { current, dispatch, ready } from './store.js';
import { ON_TAB, isLive } from './view.js';

const AGAIN_MS = [500, 1000, 2000, 4000, 8000];
/** How many times one walk may ask its page for a fresh ticket, and how long it waits for the page to hand one over. */
const REFRESHES = 2;
const FRESH_MS = 15_000;
let tries = 0;
let connect = () => undefined;
let hangUp = () => undefined;
/** The worker's own connect, and a way to drop the socket it holds. */
export function dial(dialer, drop) { connect = dialer; hangUp = drop; }

/**
 * A development build with an `outing.json` beside the worker (the browser tests write one) walks without a
 * hand-off. The store build never does.
 */
let built = BUILD.devHosts ? undefined : null;
async function builtIn() {
  if (built === undefined) {
    try { built = await (await fetch(chrome.runtime.getURL('outing.json'))).json(); } catch { built = null; }
  }
  return built;
}

const kept = async () => (await chrome.storage.session.get('handoff')).handoff ?? null;

/** The walk is over for want of a connection. */
function lost() {
  dispatch({ type: 'fail', reason: 'connection' });
  void chrome.storage.session.remove('handoff');
}

/** Asks our outing page for a fresh ticket by reloading it: its content script hands the new block over ({@link take}). */
let refreshing = false;
async function refresh() {
  if (refreshing) return;
  refreshing = true;
  try {
    const handoff = await kept();
    if (!handoff || current().state !== 'waiting') return;
    if ((handoff.refreshes ?? 0) >= REFRESHES || typeof handoff.tabId !== 'number') { lost(); return; }
    await chrome.storage.session.set({ handoff: { ...handoff, refreshes: (handoff.refreshes ?? 0) + 1 } });
    // Only the tab the hand-off came from, and only while it is still our outing page.
    const tab = await chrome.tabs.get(handoff.tabId).catch(() => null);
    if (!tab || !isOutingPage(tab.url ?? '')) { lost(); return; }
    await chrome.tabs.reload(handoff.tabId);
    // A page that hands nothing new over (the outing ended meanwhile) leaves nothing to wait for.
    setTimeout(async () => {
      const now = await kept();
      if (now?.ticket === handoff.ticket && current().state === 'waiting') lost();
    }, FRESH_MS);
  } catch {
    lost();
  } finally {
    refreshing = false;
  }
}

/** Where to connect, if anywhere: a hand-off still waiting for its walk, on a ticket not yet spent, else the build's own address. */
export async function whereTo() {
  await ready;
  const handoff = await kept();
  if (handoff && current().state === 'waiting') {
    // A spent ticket opens nothing: the page is asked for another.
    if (handoff.spent) { void refresh(); return null; }
    // A journey the person's agent started connects only under the account server it was taken on for (REN-3189).
    if (Array.isArray(handoff.authorized)) {
      const { accountServer } = await chrome.storage.local.get('accountServer').catch(() => ({}));
      if ((accountServer ?? null) !== (handoff.issuer ?? null)) { void endAgentJourney(); return null; }
    }
    grant(handoff.allow, { agentJourney: Array.isArray(handoff.authorized) });
    openIn(handoff.windowId);
    watchedFromTerminal(handoff.terminal ? handoff.tabId : null);
    adoptIn(typeof handoff.adopt === 'number' ? { tabId: handoff.adopt, site: handoff.site, device: handoff.device } : null);
    return { socket: handoff.socket, ticket: handoff.ticket };
  }
  const own = await builtIn();
  if (typeof own?.socket !== 'string') return null;
  grant(own.allow);
  openIn(null);
  watchedFromTerminal(null);
  adoptIn(null);
  return { socket: own.socket };
}

/** The socket opened: its ticket is spent, and said so where a worker that starts again reads it. */
export async function linked() {
  tries = 0;
  const handoff = await kept();
  if (handoff && !handoff.spent) await chrome.storage.session.set({ handoff: { ...handoff, spent: true } });
}

/** Why the hub closed the socket, as its close says it (the server's close reasons). */
const CLOSED = { replaced: 'replaced', over: 'outing over', cancelled: 'cancelled', undriven: 'no driver came', switchedOff: 'switched off' };

/**
 * The socket closed. A walk on its tab has lost whoever was driving it, unless the server said the outing was called
 * off or is over. A walk still waiting for its tab connects again, by the rule above.
 */
export function unlinked({ opened = false, reason = '' } = {}) {
  const { state } = current();
  // The person called it off somewhere else (the command): that is a stop, not a failure.
  if (reason === CLOSED.cancelled) { dispatch({ type: 'stop' }); void chrome.storage.session.remove('handoff'); return; }
  // Walks were switched off on the server: said once, waiting or on the tab, and nothing tries again.
  if (reason === CLOSED.switchedOff) { dispatch({ type: 'fail', reason: 'switched-off' }); void chrome.storage.session.remove('handoff'); return; }
  if (ON_TAB.includes(state)) { dispatch({ type: 'fail', reason: 'connection' }); return; }
  if (state !== 'waiting') return;
  // Another socket of this walk took this one's place: that one is the walk's now.
  if (reason === CLOSED.replaced) return;
  // The server let go before any tab opened: no walk is coming on this hand-off.
  if (reason === CLOSED.over || reason === CLOSED.undriven) { lost(); return; }
  if (opened) { void refresh(); return; }
  if (tries >= AGAIN_MS.length) { void refresh(); return; }
  setTimeout(() => { void connect(); }, AGAIN_MS[tries]);
  tries += 1;
}

async function take(text, sender, sees) {
  await ready;
  // Chrome's own account of who sent it: the top frame of a tab on our outing page, through this extension's script.
  if (sender.id !== chrome.runtime.id || sender.frameId !== 0 || !sender.tab || !isOutingPage(sender.url ?? '')) return { ok: false, why: 'origin' };
  // On this machine, only the stack of the account server the person chose (handoff.js): never any other port.
  const { accountServer } = await chrome.storage.local.get('accountServer').catch(() => ({}));
  const read = readHandoff(text, sender.url, accountServer);
  if (!read.ok) return read;
  // How the persona's card says it sees the page: beside the block on the page (its `data-sees`), never in it, as
  // builds before the sight filter refuse a block that carries it. No panel picks on this path, so the card's holds.
  if (read.handoff.persona.sees === undefined && CARD_SIGHTS.includes(sees)) read.handoff.persona = { ...read.handoff.persona, sees };
  const before = await kept();
  const from = { windowId: sender.tab.windowId, tabId: sender.tab.id, terminal: new URL(sender.url).searchParams.get('from') === 'terminal' };
  withdrawJourney();
  if (isLive(current())) {
    if (before?.outing !== read.handoff.outing) return { ok: false, why: 'busy' };
    // A journey the person's agent started is never handed over again by a page: its limits stay as they were taken.
    if (Array.isArray(before?.authorized)) return { ok: false, why: 'busy' };
    // The same walk, handed over again. While it still waits for its tab, a new ticket is a fresh way in (the page
    // was reloaded for one, or the person reloaded it); the same ticket again changes nothing.
    if (current().state !== 'waiting') return { ok: true };
    if (before.ticket !== read.handoff.ticket) {
      await chrome.storage.session.set({ handoff: { ...read.handoff, ...from, refreshes: before.refreshes ?? 0 } });
      tries = 0;
      hangUp();
      void connect();
    }
    return { ok: true };
  }
  // A socket left open by an earlier walk is not this one's (`claim` hangs it up).
  return claim(() => true, { ...read.handoff, ...from }, read.handoff);
}

/**
 * A walk of the person's own tab, which the account worker started (account/worker.js): its block, the tab, and the width it runs at
 * (driver.js `DEVICES`; anything else keeps the tab's own), and how the persona sees it (sight.js). Kept as `adopt`, never as
 * `tabId`: there is no page of ours to reload for a fresh ticket, so a spent one ends the walk.
 */
export async function adopt(text, tabId, device, sees) {
  await ready;
  const { accountServer } = await chrome.storage.local.get('accountServer').catch(() => ({}));
  const read = readStartedHandoff(text, accountServer);
  if (!read.ok) return read;
  const tab = await chrome.tabs.get(tabId).catch(() => null);
  return taken(read, tab, device, sees);
}

/**
 * A journey the person's own agent started, which the account worker starts with no page and no press (REN-3189,
 * account/waiting.js): its block, read only for sites the person always allows (`agentSites`, walks/agent.js), walked in
 * a tab of its own at where it starts. As a walk of their own tab, a spent ticket ends it: no page of ours gives another.
 * The walk is as visible and stoppable as any: its pill on the page, Stop always there.
 */
/** Moves on, at once, when an agent journey is ended (sign-out, a switch): a start still in flight never claims after. */
let agentEpoch = 0;
/**
 * Where agent journeys stand now: taken before asking the server to start one, and checked after, so a sign-out or a
 * switch while that request is out ends it, though the start itself begins after (cross-model floor read on #1932).
 */
export const agentJourneyToken = () => agentEpoch;
export async function startAgentJourney(text, sees, wanted = () => true, once = null) {
  const epoch = agentEpoch;
  const still = () => epoch === agentEpoch && wanted();
  await ready;
  const { accountServer, agentSites } = await chrome.storage.local.get(['accountServer', 'agentSites']).catch(() => ({}));
  // `once`: a site the person allowed for this journey alone, where they started it: never kept in their list, and
  // only as this journey's own start.
  const onceOnly = typeof once === 'string' ? [once] : [];
  const read = readAgentHandoff(text, accountServer, [...(Array.isArray(agentSites) ? agentSites : []), ...onceOnly]);
  if (!read.ok) return read;
  if (onceOnly.length && read.handoff.site !== once) return { ok: false, why: 'url' };
  // No tab of ours yet: the walk opens its own, blank, grouped and guarded before it goes to the start (driver.js
  // `open`), so nothing loads before the walk's guard and its Stop are there. In the window in front, as Chrome has it.
  const front = await chrome.windows.getLastFocused().catch(() => null);
  const authorized = [...new Set([read.handoff.site, ...read.handoff.allow])];
  // Every site it needs is still always allowed at the moment it is taken on: one taken out meanwhile stops it here,
  // before the removal listener could see a walk. Its start is granted too, so a public start opens (driver.js `admit`).
  const allowed = async () => {
    const now = (await chrome.storage.local.get('agentSites').catch(() => ({}))).agentSites;
    return authorized.every((origin) => onceOnly.includes(origin) || (Array.isArray(now) && now.includes(origin)));
  };
  return claim(still, { ...read.handoff, allow: authorized, windowId: front?.id ?? null, authorized, ...(onceOnly.length ? { once: onceOnly } : {}), issuer: accountServer ?? null, ...(SIGHTS.includes(sees) ? { sees } : {}) }, read.handoff, allowed);
}

/**
 * Ends a journey the person's agent started, at once, wherever it is (REN-3189): their sign-out or a switch of server
 * (account/worker.js) means it is no longer theirs to walk. Under way, by its own Stop, so the server hears; still waiting
 * for its tab, by dropping the hand-off and its socket.
 */
export async function endAgentJourney() {
  // Before anything waits: a start still in flight sees this and claims nothing.
  agentEpoch += 1;
  await ready;
  const handoff = await kept();
  if (!Array.isArray(handoff?.authorized)) return;
  // The walk's own Stop, waiting or under way: it stops any tab still opening and tells the server if it can hear.
  if (isLive(current())) await command('stop');
  await chrome.storage.session.remove('handoff').catch(() => undefined);
  hangUp();
}

/** Takes `tab` for the walk `read` describes, once its address is the walk's site. */
async function taken(read, tab, device, sees) {
  let at = null;
  try { at = new URL(tab?.url ?? '').origin; } catch { /* no address */ }
  if (at !== read.handoff.site) return { ok: false, why: 'tab' };
  return claim(() => true, { ...read.handoff, adopt: tab.id, windowId: tab.windowId, ...(Object.hasOwn(DEVICES, device) ? { device } : {}), ...(SIGHTS.includes(sees) ? { sees } : {}) }, read.handoff);
}

/**
 * The one way a walk is taken on, for every way one comes (a page, the person's own tab, their agent's journey): one at a
 * time, so two never both think they have it. `still`: whether the start is still wanted (the same sign-in and server).
 */
let claiming = false;
async function claim(still, kept, handoff, allowed = async () => true) {
  if (claiming || !still()) return { ok: false, why: 'busy' };
  // A waiting journey's question in the side panel only offers one: it gives way to a walk taken on (`take` too).
  withdrawJourney();
  if (isLive(current())) return { ok: false, why: 'busy' };
  claiming = true;
  // Anything else that took the browser meanwhile (the person's own agent opening a page) is seen after the waits.
  const was = current().state;
  try {
    await chrome.storage.session.set({ handoff: kept });
    await chrome.storage.local.set({ linked: true });
    // Checked last, after every wait: nothing between this and the walk being under way lets a removal slip past.
    if (!(await allowed()) || !still() || current().state !== was || isLive(current())) { await chrome.storage.session.remove('handoff').catch(() => undefined); return { ok: false, why: 'busy' }; }
    rearm();
    dispatch({ type: 'handoff', handoff });
  } finally {
    claiming = false;
  }
  tries = 0;
  hangUp();
  void connect();
  return { ok: true };
}

// A site the person takes out of Always allow (Options) stops their agent's journey that needs it, wherever it is: they
// asked for it to stop there (REN-3189). The walk's own Stop, so the server hears who ended it.
chrome.storage.onChanged?.addListener((changes, area) => {
  if (area !== 'local' || !changes.agentSites) return;
  const now = new Set(Array.isArray(changes.agentSites.newValue) ? changes.agentSites.newValue : []);
  const was = new Set(Array.isArray(changes.agentSites.oldValue) ? changes.agentSites.oldValue : []);
  void chrome.storage.session.get('handoff').then(({ handoff }) => {
    // A site allowed for this journey alone is in no list: taking another out never stops it. Taking that site itself
    // out of the list does, even when it was allowed once as well: the person asked for it to stop there.
    const once = Array.isArray(handoff?.once) ? handoff.once : [];
    const out = (origin) => !now.has(origin) && (was.has(origin) || !once.includes(origin));
    if (Array.isArray(handoff?.authorized) && handoff.authorized.some(out) && isLive(current())) void command('stop');
  }).catch(() => undefined);
});

// The outing page's content script keeps a port open to this worker, so that it hears when the worker is ended
// (handoff-content.js). One thing is said on it: that no walk is waiting, so the page need not wake the worker again.
// Any other port is left alone.
chrome.runtime.onConnect.addListener((port) => {
  if (port.name !== 'outing-page') return;
  void ready.then(() => { if (current().state !== 'waiting') port.postMessage({ rest: true }); }).catch(() => undefined);
});

/** Our pages whose click opens the panel: the outing page, and those the account adds (account/worker.js, the Pro welcome page). */
const panelPages = [isOutingPage];
export const opensPanel = (test) => { panelPages.push(test); };

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (typeof message?.handoff === 'string') {
    void take(message.handoff, sender, message.sees).then(respond, () => respond({ ok: false, why: 'malformed' }));
    return true;
  }
  // A click on one of those pages opens the panel for that tab only: called here and now, while Chrome still counts the click.
  if (message?.panel === 'open' && sender.id === chrome.runtime.id && sender.tab && panelPages.some((test) => test(sender.url ?? ''))) {
    void openTabPanel(sender.tab.id);
  }
  return false;
});
