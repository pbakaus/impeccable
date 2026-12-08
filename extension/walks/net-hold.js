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
// key at a sign-in pause, and when the walk ends. Every rule of ours is removed when this worker starts, looked at again
// with each request the tab asks for, and often while any is up, so none outlives its walk.
import { endWalk, fail, hooks, note, walk, writesHeld, writesHeldElsewhere } from './driver.js';
import { STAGING_APP, STAGING_READ_ONLY, STAGING_REFUSED } from './guard.js';

/**
 * A RE2 filter for one of the guard's path patterns on the staging app: what the Fetch hold doesn't see (a frame in a
 * process of its own, a worker, a popup's first moments) meets the same pages refused. By the path as written, not
 * decoded: the second layer, where the guard's own check is the first.
 */
const stagingFilter = (pattern) => `^https://${STAGING_APP.replace(/\./g, '\\.')}\\.?(:443)?${pattern.source.replace(/^\^/, '').replaceAll('(\\/|$)', '([/?#]|$)')}`;

const FRAMES = 20541;
const ELSEWHERE = 20542;
/**
 * The person's own agent on our staging app (guard.js): a rule a page, in its tab and from its sites, numbered from
 * here. One pattern a rule: Chrome takes no regular expression past a small memory bound (measured: the patterns joined
 * into one are refused as `memoryLimitExceeded`, each alone is taken).
 */
const STAGING_FIRST = 20550;
const WRITES = ['post', 'put', 'patch', 'delete', 'connect', 'other'];
/** Every kind of request, the top of a tab included: a rule leaves that out unless it is named. */
const EVERY_KIND = { resourceTypes: ['main_frame', 'sub_frame', 'stylesheet', 'script', 'image', 'font', 'object', 'xmlhttprequest', 'ping', 'csp_report', 'media', 'websocket', 'webtransport', 'webbundle', 'other'] };
const RECHECK_MS = 250;
/** Each page refused whatever the method, then each the agent may only look at: its filter and the methods held. */
const STAGING_PAGES = [...STAGING_REFUSED.map((p) => [stagingFilter(p), null]), ...STAGING_READ_ONLY.map((p) => [stagingFilter(p), WRITES])];
const OURS = [FRAMES, ELSEWHERE, ...STAGING_PAGES.flatMap((_, n) => [STAGING_FIRST + 2 * n, STAGING_FIRST + 2 * n + 1])];

/** The tabs that were open when the walk began, besides its own: the person's, left alone. None when Chrome would not list them. */
let theirs = [];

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
  // The walked tab's own hold follows the Fetch hold (lifted for the moments after the person's own press at a sign-in);
  // the hold beyond it (a tab the walk opened, a worker) never lifts for that: the person's sign-in isn't theirs.
  return [...staging,
    ...(writesHeld() ? [{ id: FRAMES, priority: 1, action: block, condition: { tabIds: [walk.tabId], excludedInitiatorDomains: sites, requestMethods: WRITES, ...EVERY_KIND } }] : []),
    ...(writesHeldElsewhere() ? [{ id: ELSEWHERE, priority: 1, action: block, condition: { excludedTabIds: [walk.tabId, ...theirs], initiatorDomains: sites, requestMethods: WRITES, ...EVERY_KIND } }] : []),
  ];
}

/** In the agent's tab, all but its own page's loads (the Fetch hold answers those, told); elsewhere, what its sites start. */
function stagingRules(sites, block) {
  const notTop = { resourceTypes: EVERY_KIND.resourceTypes.filter((kind) => kind !== 'main_frame') };
  return STAGING_PAGES.flatMap(([regexFilter, methods], n) => {
    const page = { regexFilter, isUrlFilterCaseSensitive: false, ...(methods ? { requestMethods: methods } : {}) };
    return [
      { id: STAGING_FIRST + 2 * n, priority: 2, action: block, condition: { tabIds: [walk.tabId], ...page, ...notTop } },
      { id: STAGING_FIRST + 2 * n + 1, priority: 2, action: block, condition: { excludedTabIds: [walk.tabId, ...theirs], initiatorDomains: sites, ...page, ...EVERY_KIND } },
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

hooks.opened.push(async (tab) => {
  // Asked twice. Still unknown, the person's tabs are not left out: ELSEWHERE is all that holds a form the walk posts
  // into a new tab, and the site's workers, and a rule cannot leave out tabs it is not told of without letting those
  // through too. Their tabs on the walk's site then cannot write either while the walk's writes are held.
  const list = () => Promise.resolve().then(() => chrome.tabs.query({}));
  const open = (await list().catch(() => null)) ?? (await list().catch(() => null));
  if (!open) { console.warn('walk network rules: the person’s tabs could not be listed', 'tabs'); note('tab-query'); }
  theirs = (open ?? []).map((one) => one.id).filter((id) => Number.isInteger(id) && id !== tab.tabId);
  await sync();
});
hooks.closed.push(() => sync());
hooks.held.push(() => sync());
// The Fetch hold decides each request as it comes, on the same clock: the rules are brought in line as it does.
hooks.event.push((method) => { if (method === 'Fetch.requestPaused') sync().catch(() => undefined); });

// A worker that starts has no walk: whatever rules a last one left go.
void sync();
