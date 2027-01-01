// The write hold's second layer: Chrome's own request rules, beside the debugger's Fetch hold (guard.js).
//
// The Fetch hold sees what the walked tab's page asks for. It does not see a form the page posts into a new tab (that
// tab's first request is the post itself), a shared worker's or a service worker's requests (no tab: Chrome's tab -1),
// nor a frame Chrome runs in a process of its own. While a walk drives and its writes are closed, two session rules
// block every request that is not a GET, HEAD or OPTIONS (measured on Chrome for Testing 156):
//   - FRAMES: in the walked tab, sent by anything but the walk's own sites: a frame on another site.
//   - ELSEWHERE: anywhere but the walked tab and the tabs open when the walk began, sent by the walk's own sites: a
//     tab the walk opened, and every worker of those sites.
// Neither touches what the walked tab's own page sends: a rule beats the Fetch hold to it (measured: a fetch then sees a
// network error, not the hold's 403, and a held form lands the tab on Chrome's error page), so that stays the Fetch
// hold's.
//
// Trade-off: a worker has no tab, so a rule can only tell its site, and only by name: no port, subdomains included. While
// writes are closed, a worker of the walk's site in the person's other tabs (`localhost` on any port, too) cannot write
// either, nor can a tab on that site the person opens during the walk. Their other tabs' pages are untouched.
//
// Not held, by choice: WebSockets. A rule can stop a socket opening, not what it sends. Most sockets open with the page,
// while writes are closed, and live on once they open, so blocking opens would leave live pages and dev servers'
// reloads dead without holding a socket a deed opened.
//
// The rules follow the Fetch hold's own word (driver.js `writesHeld`), so the two never disagree: up while a walk drives
// with its writes closed; down when writes open, the person takes over, for the moments after the person's own press or
// key at a sign-in pause, and when the walk ends.
//
// THE ORIGIN BOUNDARY (REN-3192), apart from that hold and never lifted by a write window. What it promises (Paul, Loop
// answer 01a2544b-953c-79b5-8984-0d5151588627): while the walk drives, nothing it causes WRITES anywhere but the exact
// origins it may write to, by any path. Reads are not held, by design: an off-site GET (an image, a script, a frame's
// page) and a WebSocket, whose messages a rule can't see, go as they would without the walk.
//   - FRAMES_OUT: in the walked tab, every write but its top document's own navigation (the Fetch hold answers that):
//     a frame on any site, the page's own fetches. At a sign-in pause, not what the top document itself sends: the
//     person signs in, and a sign-in on another site posts to itself step after step (Google, Okta, Auth0).
//   - ELSEWHERE_OUT: anywhere but the walked tab and the person's tabs (a popup, a worker: Chrome's tab -1), every
//     write the walk's sites start, or any site a frame in the walked tab was loaded from (a frame's shared worker).
//     A frame's host is added before its page loads (driver.js `frameHosts`), so none of its workers runs ahead of it.
//   - POPUP_POSTS: in any tab but the walked tab and the person's, every write, whoever started it: a frame on another
//     site can open a tab or post a form into one, and that tab's page goes on to write. Not tab -1 (every site's
//     workers, browser-wide): ELSEWHERE_OUT holds the walk's. A tab the person opens while the walk runs joins theirs
//     (`personOpened`).
//   - WRITABLE: what lets a write through those three, priority 2 above them: one rule for each exact origin the walk
//     may write to, by address (`|http://localhost:3000/`), so not its subdomains, other ports, or another scheme
//     (measured on Chrome for Testing 158). The write hold's rules stand above it (3), the staging app's above all (4).
//   - ARTIFACT: Claude's own page opening an artifact it holds (guard.js `ARTIFACT_PAGE`), priority 2 as WRITABLE: the pass
//     its script posts from the walked tab to that artifact's own host, at one path. Nothing the artifact itself sends.
// So an open write window lets the walk write to its own origins and nowhere else, as the Fetch hold already does for
// the walked page itself. Up whenever the walk drives (driver.js `boundaryHeld`): down while the person drives (taken
// over), on a `free` walk, for the person's own agent, and when the walk ends: then the tab is the person's like any
// other, and its page's own timers may still send what it holds to its own site (ruled 8 Dec, REN-3192). Every rule
// of ours is removed when this worker starts, looked at again with each request the tab asks for, and often while any
// is up, so none outlives its walk.
import { artifactHosts, boundaryHeld, endWalk, fail, frameHosts, hooks, lookedFrames, note, onlyVisited, signingInFrom, walk, writesHeld, writesHeldElsewhere } from './driver.js';
import { ARTIFACT_PAGE, ARTIFACT_PASS, STAGING_APP, STAGING_READ_ONLY, STAGING_REFUSED, isOwnPage } from './guard.js';

/**
 * A RE2 filter for one of the guard's path patterns on the staging app: what the Fetch hold doesn't see (a frame in a
 * process of its own, a worker, a popup's first moments) meets the same pages refused. By the path as written, not
 * decoded: the second layer, where the guard's own check is the first.
 */
const stagingFilter = (pattern) => `^https://${STAGING_APP.replace(/\./g, '\\.')}\\.?(:443)?${pattern.source.replace(/^\^/, '').replaceAll('(\\/|$)', '([/?#]|$)')}`;

const FRAMES = 20541;
const ELSEWHERE = 20542;
const FRAMES_OUT = 20543;
const ELSEWHERE_OUT = 20544;
const POPUP_POSTS = 20545;
/** While writes are held: every write in a tab neither the walk's nor the person's, above WRITABLE (cross-model read). */
const POPUP_HOLD = 20546;
/**
 * The person's own agent on our staging app (guard.js): a rule a page, in its tab and from its sites, numbered from
 * here. One pattern a rule: Chrome takes no regular expression past a small memory bound (measured: the patterns joined
 * into one are refused as `memoryLimitExceeded`, each alone is taken).
 */
const STAGING_FIRST = 20550;
/** The exact origins the walk may write to, one allow rule each, numbered from here (no more than `WRITABLE_MAX`). */
const WRITABLE_FIRST = 20600;
const WRITABLE_MAX = 40;
/** The sites a free walk visited that sit above one of its own, a rule each, numbered from here (`visitedRules`). */
const VISITED_FIRST = 20700;
const VISITED_MAX = 10;
/** What those sites and their frames write from the walked tab: a rule, and one for each that sits above, as VISITED_FIRST. */
const VISITED_TAB = 20547;
/** What a frame that names no site (a sandboxed one) writes there, while the tab is on such a site or has just left it. */
const VISITED_UNNAMED = 20548;
/** Claude's page opening the artifacts it holds (`artifactRules`). */
const ARTIFACT = 20549;
const VISITED_TAB_FIRST = VISITED_FIRST + VISITED_MAX;
const WRITES = ['post', 'put', 'patch', 'delete', 'connect', 'other'];
/** Every kind of request, the top of a tab included: a rule leaves that out unless it is named. */
const EVERY_KIND = { resourceTypes: ['main_frame', 'sub_frame', 'stylesheet', 'script', 'image', 'font', 'object', 'xmlhttprequest', 'ping', 'csp_report', 'media', 'websocket', 'webtransport', 'webbundle', 'other'] };
const RECHECK_MS = 250;
/** Each page refused whatever the method, then each the agent may only look at: its filter and the methods held. */
const STAGING_PAGES = [...STAGING_REFUSED.map((p) => [stagingFilter(p), null]), ...STAGING_READ_ONLY.map((p) => [stagingFilter(p), WRITES])];
const OURS = [FRAMES, ELSEWHERE, FRAMES_OUT, ELSEWHERE_OUT, POPUP_POSTS, POPUP_HOLD, VISITED_TAB, VISITED_UNNAMED, ARTIFACT, ...STAGING_PAGES.flatMap((_, n) => [STAGING_FIRST + 2 * n, STAGING_FIRST + 2 * n + 1]), ...Array.from({ length: WRITABLE_MAX }, (_, n) => WRITABLE_FIRST + n), ...Array.from({ length: 2 * VISITED_MAX }, (_, n) => VISITED_FIRST + n)];
/** Every kind but a tab's top document, which the Fetch hold answers in the walked tab. */
const NOT_TOP = { resourceTypes: EVERY_KIND.resourceTypes.filter((kind) => kind !== 'main_frame') };

/**
 * The person's tabs, left alone: those open when the walk began, besides its own (none when Chrome would not list them),
 * and those they open while it runs (`personOpened`).
 */
let theirs = [];

/**
 * How a tab's first page came that only the person brings about: typed in the address bar, a bookmark or a shortcut, a
 * start page, the omnibox's own suggestion (Chrome's transition types). A page opens tabs as `link` or `form_submit`,
 * and so does a site's service worker (`clients.openWindow`).
 */
const BY_HAND = new Set(['typed', 'auto_bookmark', 'generated', 'keyword', 'keyword_generated', 'start_page', 'auto_toplevel']);
/** New tabs, from their creation until it's known whose they are: id to whether nothing opened them. */
const pending = new Map();

/**
 * A tab the person opened while the walk runs joins theirs (cross-model floor read on #1955: a tab with no opener is not
 * proof). One their own tab opened, at once. One nothing opened, once its first page came by their hand (`BY_HAND`),
 * as a popup with no opener, or a service worker's window, never does. Chrome names the opener of every tab a page
 * opens, a noopener popup and a form a frame on another site posts into a new tab included (Chrome for Testing 158).
 * Every new tab is held until it's let go, so one seen late is held, never let through.
 */
function personOpened(tab) {
  if (!walk || !Number.isInteger(tab.id) || tab.id === walk.tabId) return;
  if (Number.isInteger(tab.openerTabId)) { if (theirs.includes(tab.openerTabId)) theirsToo(tab.id); return; }
  pending.set(tab.id, true);
}
function theirsToo(tabId) {
  pending.delete(tabId);
  if (!walk || theirs.includes(tabId)) return;
  theirs = [...theirs, tabId];
  sync().catch(() => undefined);
}
chrome.tabs?.onCreated?.addListener(personOpened);
chrome.webNavigation?.onCommitted?.addListener(({ tabId, frameId, transitionType }) => {
  if (frameId !== 0 || !pending.has(tabId)) return;
  if (BY_HAND.has(transitionType)) theirsToo(tabId); else pending.delete(tabId);
});

/** Exact web origins (scheme, host, port as Chrome writes them), for an address filter: no path, no trailing dot. */
const exactOrigins = (origins) => [...new Set(origins.map((origin) => {
  try { const { protocol, origin: exact } = new URL(origin); return /^https?:$/.test(protocol) ? exact.toLowerCase() : ''; } catch { return ''; }
}).filter(Boolean))];

/** The walk's sites by name, as a rule takes them: no scheme, no port, no brackets. */
const hostsOf = (origins) => [...new Set(origins.map((origin) => {
  try { return new URL(origin).hostname.replace(/^\[|\]$/g, '').replace(/\.$/, '').toLowerCase(); } catch { return ''; }
}).filter(Boolean))];

/** The rules the walk needs right now: the write hold's while it drives with writes closed, the staging app's while an agent may use it. */
function wanted() {
  if (!walk) return [];
  const sites = hostsOf(walk.allowed);
  if (sites.length === 0) return [];
  const block = { type: 'block' };
  const staging = walk.agent && sites.includes(STAGING_APP) ? stagingRules(sites, block) : [];
  // What the walk's own sites, or any frame it loaded, may start: their workers, and tabs they open.
  const starters = [...new Set([...sites, ...hostsOf(frameHosts().map((host) => `http://${host}`))])];
  const signingIn = signingInFrom();
  const boundary = boundaryHeld() ? [
    { id: FRAMES_OUT, priority: 1, action: block, condition: { tabIds: [walk.tabId], ...(signingIn ? { excludedInitiatorDomains: hostsOf([signingIn]) } : {}), requestMethods: WRITES, ...NOT_TOP } },
    { id: ELSEWHERE_OUT, priority: 1, action: block, condition: { excludedTabIds: [walk.tabId, ...theirs], initiatorDomains: starters, requestMethods: WRITES, ...EVERY_KIND } },
    { id: POPUP_POSTS, priority: 1, action: block, condition: { excludedTabIds: [walk.tabId, -1, ...theirs], requestMethods: WRITES, ...EVERY_KIND } },
    ...writableRules(),
    ...artifactRules(),
  ] : visitedRules(block);
  // The write hold, above WRITABLE: the walked tab's follows the Fetch hold (lifted for the moments after the person's
  // own press at a sign-in); beyond it (a tab the walk or a page opened, a worker), it never lifts for that. A tab that
  // is neither the walk's nor the person's writes nowhere while writes are held, its own site's pages included: an
  // allowed origin's WRITABLE must not let a popup on another site post to the walk's site (cross-model read).
  return [...staging, ...boundary,
    ...(writesHeld() ? [{ id: FRAMES, priority: 3, action: block, condition: { tabIds: [walk.tabId], excludedInitiatorDomains: sites, requestMethods: WRITES, ...EVERY_KIND } }] : []),
    ...(writesHeldElsewhere() ? [
      { id: ELSEWHERE, priority: 3, action: block, condition: { excludedTabIds: [walk.tabId, ...theirs], initiatorDomains: starters, requestMethods: WRITES, ...EVERY_KIND } },
      { id: POPUP_HOLD, priority: 3, action: block, condition: { excludedTabIds: [walk.tabId, -1, ...theirs], requestMethods: WRITES, ...EVERY_KIND } },
    ] : []),
  ];
}

/** What lets a write through to the exact origins the walk may write to. Never our own app's, whatever a walk was given (cross-model read). */
const writableRules = (where = {}) => exactOrigins(walk.writable).filter((origin) => !isOwnPage(`${origin}/`, walk.agent)).slice(0, WRITABLE_MAX)
  .map((origin, n) => ({ id: WRITABLE_FIRST + n, priority: 2, action: { type: 'allow' }, condition: { ...where, urlFilter: `|${origin}/`, requestMethods: WRITES, ...EVERY_KIND } }));

/** What lets Claude's page open an artifact it holds: one rule for all of them, the Fetch hold judging the exact address. */
const artifactRules = () => {
  const hosts = artifactHosts();
  return hosts.length ? [{ id: ARTIFACT, priority: 2, action: { type: 'allow' }, condition: { tabIds: [walk.tabId], initiatorDomains: hostsOf([ARTIFACT_PAGE]), requestDomains: hosts, urlFilter: `|https://*${ARTIFACT_PASS}^`, requestMethods: ['post'], resourceTypes: ['xmlhttprequest'] } }] : [];
};

/**
 * On a free walk, once the person let it onto another site: that site only looks, so what it or a frame starts beyond
 * the walked tab writes nowhere, nor does a tab that is neither the walk's nor the person's. In the walked tab, what it
 * and its frames send goes to the walk's own sites alone, as the Fetch hold has it, which hears nothing of a frame in a
 * process of its own once its page is left (measured on Chrome for Testing 160). The walk's own sites'
 * workers stay theirs, one under a visited site included (a rule's domain takes in its subdomains): that visited site
 * has a rule of its own, so what it leaves out never lets go of another visited site (Greptile on this PR).
 */
function visitedRules(block) {
  const visited = hostsOf(onlyVisited());
  if (visited.length === 0) return [];
  const own = hostsOf(walk.writable);
  const framed = (hosts) => hostsOf(hosts.map((host) => `http://${host}`)).filter((host) => !own.includes(host));
  const under = (site) => own.filter((host) => host.endsWith(`.${site}`));
  const startedBy = (sites, id, first, where) => {
    const starters = [...new Set(sites)];
    const above = starters.filter((site) => under(site).length > 0).slice(0, VISITED_MAX);
    const plain = starters.filter((site) => !above.includes(site));
    return [
      ...(plain.length ? [{ id, priority: 1, action: block, condition: { ...where, requestMethods: WRITES, initiatorDomains: plain } }] : []),
      ...above.map((site, n) => ({ id: first + n, priority: 1, action: block, condition: { ...where, requestMethods: WRITES, initiatorDomains: [site], excludedInitiatorDomains: under(site) } })),
    ];
  };
  const looked = lookedFrames();
  return [
    ...startedBy([...visited, ...framed(frameHosts())], ELSEWHERE_OUT, VISITED_FIRST, { excludedTabIds: [walk.tabId, ...theirs], ...EVERY_KIND }),
    // Not a host the first site shares, on another port or scheme: a rule can't tell the two apart.
    ...startedBy([...visited.filter((host) => !own.includes(host)), ...framed(looked ?? [])], VISITED_TAB, VISITED_TAB_FIRST, { tabIds: [walk.tabId], ...NOT_TOP }),
    // Such a frame can only be told by what it is not: every named site is left to the rules above.
    ...(looked ? [{ id: VISITED_UNNAMED, priority: 1, action: block, condition: { tabIds: [walk.tabId], excludedInitiatorDomains: [...new Set([...own, ...visited, ...framed(frameHosts())])], requestMethods: WRITES, ...NOT_TOP } }] : []),
    ...writableRules({ tabIds: [walk.tabId] }),
    { id: POPUP_POSTS, priority: 1, action: block, condition: { excludedTabIds: [walk.tabId, -1, ...theirs], requestMethods: WRITES, ...EVERY_KIND } },
  ];
}

/** In the agent's tab, all but its own page's loads (the Fetch hold answers those, told); elsewhere, what its sites start. */
function stagingRules(sites, block) {
  const notTop = { resourceTypes: EVERY_KIND.resourceTypes.filter((kind) => kind !== 'main_frame') };
  return STAGING_PAGES.flatMap(([regexFilter, methods], n) => {
    const page = { regexFilter, isUrlFilterCaseSensitive: false, ...(methods ? { requestMethods: methods } : {}) };
    return [
      { id: STAGING_FIRST + 2 * n, priority: 4, action: block, condition: { tabIds: [walk.tabId], ...page, ...notTop } },
      { id: STAGING_FIRST + 2 * n + 1, priority: 4, action: block, condition: { excludedTabIds: [walk.tabId, ...theirs], initiatorDomains: sites, ...page, ...EVERY_KIND } },
    ];
  });
}

let shown = null;
let chain = Promise.resolve();
let recheck = null;

async function apply() {
  const rules = wanted();
  const key = JSON.stringify(rules);
  const dnr = chrome.declarativeNetRequest;
  try {
    // Already so: nothing to set, but the recheck below still stops once nothing is up (it leaked when a first set failed).
    if (key === shown) return;
    // A walk is never driven without its rules: the Fetch hold alone doesn't see frames in a process of their own,
    // popups or workers. A Chrome that can't set them walks nothing.
    if (!dnr) { if (rules.length > 0) throw new Error('no network rules in this Chrome'); shown = '[]'; return; }
    // Both ours, always, whether or not they are up: Chrome ignores an id it does not have.
    await dnr.updateSessionRules({ removeRuleIds: OURS, addRules: rules });
    shown = key;
  } catch (err) {
    // Rules Chrome won't take leave the last ones up, never none (a looser set is never put in their place), and
    // the walk ends: it doesn't drive on what it can't guard. They're tried again until Chrome takes them (below).
    console.warn('walk network rules not set', String(err?.message ?? err));
    note('net-rules');
    if (walk) void endWalk({ event: 'stopped', by: 'guard', reason: 'unguarded' }, 'unguarded');
    throw fail('NotAllowed', 'the journey could not be guarded');
  } finally {
    // While any rule is up, or one Chrome refused stands to be set, looked at again and again: nothing that ends a walk
    // is missed, and rules left up come down once Chrome takes the change.
    const settled = shown === key;
    const again = shown !== '[]' || !settled;
    if (again && !recheck) recheck = setInterval(() => { sync().catch(() => undefined); }, RECHECK_MS);
    if (!again && recheck) { clearInterval(recheck); recheck = null; }
  }
}

/**
 * Brings the rules in line with the walk, in order: resolves once Chrome has them. The agent waits on it after the
 * person allows another site, before the tab goes there (agent.js), so no page of it runs ahead of its rules.
 */
export function sync() {
  chain = chain.then(apply, apply);
  return chain;
}

hooks.opened.push(async (tab, again) => {
  // The debugger back on the same walk: whose tabs are whose is as it was, kept by Chrome's tab events meanwhile, never
  // asked afresh, which would take a tab the walk opened for the person's (cross-model read).
  if (again) { await sync(); return; }
  // Asked twice. Still unknown, the person's tabs are not left out: ELSEWHERE is all that holds a form the walk posts
  // into a new tab, and the site's workers, and a rule cannot leave out tabs it is not told of without letting those
  // through too. Their tabs on the walk's site then cannot write either while the walk's writes are held.
  const list = () => Promise.resolve().then(() => chrome.tabs.query({}));
  const open = (await list().catch(() => null)) ?? (await list().catch(() => null));
  if (!open) { console.warn('walk network rules: the person’s tabs could not be listed', 'tabs'); note('tab-query'); }
  theirs = (open ?? []).map((one) => one.id).filter((id) => Number.isInteger(id) && id !== tab.tabId);
  // New tabs a last walk was still placing aren't this walk's to place.
  pending.clear();
  await sync();
});
hooks.closed.push(() => sync());
hooks.held.push(() => sync());
// The Fetch hold decides each request as it comes, on the same clock: the rules are brought in line as it does.
hooks.event.push((method) => { if (method === 'Fetch.requestPaused') sync().catch(() => undefined); });

// A worker that starts has no walk: whatever rules a last one left go.
void sync();
