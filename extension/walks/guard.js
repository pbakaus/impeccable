// The guard: what holds a walk to one tab and one site.
//
// THREAT NOTE
//
// A walk is our server's persona engine clicking in the person's own Chrome, signed in as them everywhere. The
// engine's own safety layer (the request boundary it installs on a browser it owns) does not exist here, so this
// file is the whole of it. It is fixed code: nothing a page shows the persona, and nothing the server asks, changes
// what it allows, but one word: a journey's `open` may say `free`, and then writes are not held (below) and
// the page may write to any origin but our own pages, from the walk's own site. Its server asks the person before a
// submit instead, and the driver asks before one the server did not mark (control.js). Every other rule here stands.
//
// It defends against a page talking the persona into
//   - leaving the site: a link, a script, a redirect, a meta refresh, a form or a `goto` to another origin never
//     leaves the browser. Every document the tab asks for is held by the debugger's Fetch domain until this file
//     answers, and the tab is opened empty with that already on, so there is no first request to race. A refused
//     navigation is aborted (the tab stays on the page it was on) and told as `blocked`.
//   - opening other tabs: a tab or window the walked tab opens is closed as soon as it starts to load, and told.
//   - acting elsewhere in this Chrome: the debugger is attached to one tab, and no op may name another. It is the tab
//     this extension opened for the walk, or, for a walk the person started from the popup on the tab they were on,
//     that tab and no other (driver.js `adopt`). Only loopback addresses and the origins the hand-off allowed may be
//     walked from a new tab; the person's own tab is walked on its own site, and refused before anything if it is ours.
//   - wandering off: another site is gone to only once the person says yes to it, on their own tab or in one the walk
//     opened where its server said it may ask (`goes`; any other walk is refused it unasked), and never to our own
//     pages, this machine or a private network address (`askable`). Only a move soon after the walk's own
//     click or key is asked about, each site once and only so many; there the walk only looks (driver.js `mayGo`).
//   - reaching our own account: our app, API and sign-in pages are refused in every build (`isOwnPage`), even when
//     the hand-off allowed them or they are on this machine. The one exception is the person's own agent (agent.js)
//     on our staging app, by the decider's word: its pages that sign in, consent, mint or revoke a credential, hold
//     the account and billing, or answer Needs you stay refused there, as top document and as a write's target.
//   - changing things elsewhere: a request that is not a GET, HEAD or OPTIONS (a form post, a fetch that writes) goes
//     only to the walk's own origins, the hand-off's `allow`; to any other origin it fails before it leaves.
//   - writing unapproved: even a write to its own origins is refused (a 409, or aborted for a form the top
//     of the page sent) unless the server opened writes (`writes`) or the person said Yes to the deed. Service
//     workers are bypassed, so what one would answer for the page passes the hold too. Taken over, the person drives:
//     only the rule above holds. Paused at a sign-in, so does what the tab sends within a few seconds of the person's
//     own press or key there (trusted, heard in the walk's world), so their own sign-in goes through and a page's
//     timer does not (driver.js `holding`).
//   - saving or sending files: a download the tab starts is cancelled and its file removed; a file picker never
//     opens; a native dialog is dismissed, but for an alert and the confirm of a press the person said Yes to
//     (driver.js `Page.javascriptDialogOpening`). The one file a walk ever gives a page is a plain square drawn in code
//     (driver.js `upload`): the op says where, never which file.
// And it fails closed: a walked tab seen anywhere it should not be loses the debugger at once, which ends the walk;
// network rules Chrome won't take end it too, with the last ones left up (net-hold.js); and no op acts until the guard
// is back after a hand-back, a write window's change or a debugger that came back (driver.js `guardReady`).
//
// What it promises, in a word (Paul, Loop answer 01a2544b-953c-79b5-8984-0d5151588627): WRITES. While the walk drives,
// nothing it causes writes anywhere but the exact origins it may write to, by any path: the page, a frame, a popup, a
// worker. Reads are not held, by design: an off-site GET and a WebSocket go as they would without the walk. And it
// covers the walk while it runs: once the walk ends (Stop, or done), the tab is the person's like any other, and its
// page's own timers may still send what it holds to its own site (ruled 8 Dec, REN-3192).
//
// It knowingly does NOT defend
//   - the walked site from the walk. The site is trusted to be walked as whoever is signed in to it: the persona
//     can do there whatever that person can.
//   - against a popup's first moments. Chrome gives an extension no way to hold a new tab before it loads (the
//     debugger's auto-attach does not reach a popup; measured on Chrome 156). A popup is closed as soon as it has an
//     address or starts to load, and a second after it exists at the latest, so the address it was opened on can be
//     requested, with that site's cookies, and its page can begin to run before the tab is gone: to read only, for its
//     writes are blocked (net-hold.js: to the walk's own sites while writes are closed, to any other site whenever the
//     walk drives, REN-3192). The persona never sees or touches it. How much gets out in a person's Chrome is not
//     measured: the test browser holds new tabs.
//   - frames inside the page reading where they like. An embedded frame may be on any origin, as on the open web; only
//     the top-level document is held to the site. The persona's hand never reaches into a frame on another site, as its
//     keys don't (driver.js `frameAt`). A frame Chrome runs in a process of its own (most frames on another
//     site) is a debugger target of its own, which Chrome hands the walk waiting before it runs (`arm`, REN-3192): the
//     same hold goes on it first, so its writes go only to the walk's own origins, held as the walk's are, and a sign-in
//     page it goes to pauses the walk. Measured on Chrome for Testing 158: such a frame's POST, refused on its own
//     session, never reached its server. Behind that, its writes, and those of any worker the walk's sites or a frame's
//     site start, are blocked to anywhere but the walk's exact origins whenever the walk drives, write window and
//     sign-in pause alike, and to those origins too while writes are closed (net-hold.js). At a sign-in pause, only what
//     the tab's top document itself sends is let past, so a sign-in on another site can finish.
//   - a read that changes something, or what a WebSocket sends: a GET goes wherever it goes (the promise is writes).
//   - the instant a small download takes: the file can exist for a moment before it is removed.
//   - our own outing page. It is the trust root: the extension asks the person nothing before it starts the walk that
//     page hands over (handoff.js), so a script injected there could start one on the origins it names. To revisit
//     before the Chrome Web Store launch.
//
// Mechanism, with the evidence (a real Chrome, each attempt against a second local server that counts requests):
// Fetch at Document level stopped a link, `location =`, a meta refresh, a redirect and a `goto` with 0 requests
// off-site, and `failRequest(Aborted)` left the tab where it was. `declarativeNetRequest` would also hold the
// request, but lands the tab on Chrome's error page and cannot tell an origin from a port without one rule each.
// `webNavigation` only hears of a navigation after the request has left. `Page.setDownloadBehavior` is refused to an
// extension ("browser-level command"), hence `chrome.downloads`.

import { BUILD } from '../shared/build.js';

function refuse(message) {
  const err = new Error(message);
  err.name = 'NotAllowed';
  return err;
}

/** Whether a host is this machine: `localhost`, a name under it, 127.0.0.0/8 or ::1. By name only; nothing is resolved. */
export function isLoopback(hostname) {
  const host = String(hostname).toLowerCase();
  if (host === 'localhost' || host.endsWith('.localhost') || host === '[::1]') return true;
  const parts = host.split('.');
  return parts.length === 4 && parts[0] === '127' && parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255);
}

/**
 * Whether `url` is a person's own app as they develop it (Live, REN-2536): this machine, a `.local` or `.test` name, or a
 * private-range IPv4 (10/8, 172.16/12, 192.168/16), over http or https, and never our own pages. By name only.
 */
export function isLocalApp(url) {
  let at;
  try { at = new URL(url); } catch { return false; }
  if (!['http:', 'https:'].includes(at.protocol) || isOwnPage(url)) return false;
  const host = at.hostname.toLowerCase();
  if (isLoopback(host) || /\.(local|test)$/.test(host)) return true;
  const parts = host.split('.');
  if (parts.length !== 4 || !parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255)) return false;
  const [a, b] = parts.map(Number);
  return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

/**
 * Where Loop may take Live over (REN-2916, CHANNEL.md "Who shows Live"): the person's own app on a loopback host only
 * (localhost, 127.0.0.1, ::1, `*.localhost`), never our own pages (`app.localhost`, `api.localhost`, the consent path).
 * Narrower than `isLocalApp`: no `.local`, `.test` or private network addresses.
 */
export function isLoopLiveOrigin(url) {
  let at;
  try { at = new URL(url); } catch { return false; }
  if (!['http:', 'https:'].includes(at.protocol) || isOwnPage(url) || isConsentPage(url)) return false;
  return isLoopback(at.hostname);
}

/**
 * Our own app, API and sign-in pages, which no walk opens in any build: a walk in a signed-in Chrome must never reach
 * the account that started it. By name: `impeccable.reviews` and every host under it, every host under
 * `impeccable.style`, `impeccable-staging.style` and every host under it (staging's own zone), the local stand-ins `app.localhost` and `api.localhost`, and the sign-in dialog's path on any
 * host. Plain `localhost` stays walkable: it is where a person's own app runs.
 */
const OWN_HOSTS = [/^(.+\.)?impeccable\.reviews$/, /^.+\.impeccable\.style$/, /^(.+\.)?impeccable-staging\.style$/, /^(app|api)\.localhost$/];
const DEV_LOCAL_HOSTS = /^(app|api)\.localhost$/;
const OWN_PATHS = ['/app/oauth/authorize'];

/**
 * Our staging app, which the person's own agent may use (the decider, 15 Nov: "yes, allow staging"), never a persona
 * walk and never production, the API or the admin host. Its pages that sign in, consent, mint or revoke a credential,
 * hold the account and its billing, or answer Needs you stay refused there, for the top document and for every write.
 */
export const STAGING_APP = 'app.impeccable-staging.style';
export const STAGING_REFUSED = [
  // The host's own sign-in, billing, admin and machine doors.
  /^\/(login|log-in|sign-in|sign-up|join|billing|pro|admin|ops|oauth|cli|mcp|api|extension|mac|webhooks|\.well-known)(\/|$)/,
  // Signing in and out, consent, the CLI's authorize and token, GitHub's setup return, Discord links.
  /^\/app\/(login|logout|callback|setup|sign-in-as|oauth|cli|discord)(\/|$)/,
  // A person's or team's account, plan, members and invites, seats, terms, setup and Needs you.
  /^\/app\/[^/]+\/(account|setup|onboard|needs-you|billing|pro|settings|team|teams|invites|join|connect|terms)(\/|$)/,
  // Home itself is the app's front door; its agent poll and trial start are not.
  /^\/app\/-\/me\/(agent|trial)(\/|$)/,
  // Their writes and reads under the APIs: credentials minted or revoked, Needs-you answers, account settings, terms,
  // a repository's preview credentials, and the account's own RPC.
  /^\/app\/[^/]+\/api\/(setup-token|needs-you|capture-login|walk-sign-ins|account|terms)(\/|$)/,
  /^\/app\/[^/]+\/api\/repos\/[^/]+\/(preview-auth|before-sign-in)(\/|$)/,
  /^\/app\/[^/]+\/-\/rpc\/(account|admit)(\/|$)/,
  /^\/app\/-\/api(\/|$)/,
];
/**
 * Pages the agent may look at but never write to: their form actions (`?/lock`, `?/accountEdit`, `?/remove`) carry
 * a repository's preview credentials and test accounts, take a repository out or back in, or speak for the person
 * (notifications, support, Home's own actions).
 */
export const STAGING_READ_ONLY = [
  /^\/app\/[^/]+\/(apps|repos)(\/|$)/,
  /^\/app\/-\/(notifications|support|me)(\/|$)/,
  /^\/app\/[^/]+\/api\/repos\/[^/]+\/(preview-overrides|key-check)(\/|$)/,
];
/** Whether an address is on our staging app's host, where the agent's exception applies. */
function onStagingApp(url) {
  try { return new URL(url).hostname.toLowerCase().replace(/\.$/, '') === STAGING_APP; } catch { return false; }
}

/** Whether the agent may only look at this staging page (STAGING_READ_ONLY), as the server routes its path. */
function readOnly(url) {
  let route;
  try { route = routed(new URL(url).pathname); } catch { return true; }
  return route === null || STAGING_READ_ONLY.some((page) => page.test(route));
}

/** A path as the server routes it: decoded once, in lower case, with repeated slashes as one; null for one that won't decode. */
function routed(pathname) {
  try { return decodeURIComponent(pathname).toLowerCase().replace(/\/{2,}/g, '/'); } catch { return null; }
}

/**
 * Whether an address is one of our own app's pages that a walk never opens. `agent`: the person's own agent, for
 * which the staging app's other pages are not refused; in unpacked developer builds (`devHosts`), `app.localhost` and
 * `api.localhost` are also reachable for the person's own agent (never in the store build, and never `/app/oauth/authorize`).
 */
export function isOwnPage(url, agent = false, devHosts = BUILD.devHosts) {
  let parsed;
  try { parsed = new URL(url); } catch { return false; }
  const host = parsed.hostname.toLowerCase().replace(/\.$/, '');
  const route = routed(parsed.pathname);
  if (route === null) return true;
  const path = route.replace(/\/+$/, '');
  if (OWN_PATHS.some((own) => path === own || path.startsWith(`${own}/`))) return true;
  if (agent && devHosts && DEV_LOCAL_HOSTS.test(host) && (parsed.protocol === 'http:' || parsed.protocol === 'https:')) return false;
  if (agent && host === STAGING_APP && parsed.protocol === 'https:' && !parsed.port) {
    return STAGING_REFUSED.some((refused) => refused.test(route));
  }
  return OWN_HOSTS.some((own) => own.test(host));
}

/**
 * Where a click grants another app access beyond the page: OAuth consent and app installs (REN-2053, 17
 * Nov). The person's own agent never opens them, even on a site it is allowed on; the person can, once they take the
 * tab. By path: GitHub's OAuth authorize and device code, its app installs and their settings, and Google's OAuth
 * consent (all of accounts.google.com is a sign-in page already, signin.js).
 */
const CONSENT = [
  { host: 'github.com', path: /^\/(login\/oauth\/authorize|login\/device|apps\/[^/]+\/installations|settings\/installations|organizations\/[^/]+\/settings\/(installations|oauth_application_policy)|settings\/connections\/applications|settings\/apps\/authorizations|github-copilot\/signup)(\/|$)/ },
  { host: 'accounts.google.com', path: /^\/(o\/oauth2|signin\/oauth)(\/|$)/ },
];

/** Whether an address is a consent page no agent opens. */
export function isConsentPage(url) {
  let parsed;
  try { parsed = new URL(url); } catch { return false; }
  const host = parsed.hostname.toLowerCase().replace(/\.$/, '');
  return CONSENT.some((page) => (host === page.host || host === `www.${page.host}`) && page.path.test(parsed.pathname));
}

/** The origin of a web address, or null for anything that is not http or https. */
export function webOrigin(url) {
  try {
    const parsed = new URL(url);
    return parsed.protocol === 'http:' || parsed.protocol === 'https:' ? parsed.origin : null;
  } catch {
    return null;
  }
}

/**
 * The origins a walk that starts on `url` may be on: the allow-list as given, and the address's own origin when it
 * is loopback. Throws `NotAllowed` for an address that is neither, so nothing opens.
 */
export function admit(url, allow = [], agent = false) {
  const origin = webOrigin(url);
  if (!origin) throw refuse('a journey opens http and https addresses only');
  if (isOwnPage(url, agent)) throw refuse(`a journey never opens ${origin}${new URL(url).pathname}`);
  // Never our own app's origins, though a hand-off lists them (cross-model read): the guard's own pages stay refused, and
  // the network rules never let a write through to them. The person's own agent keeps the staging app it may use.
  const listed = allow.filter((entry) => typeof entry === 'string' && webOrigin(entry) === entry && !isOwnPage(`${entry}/`, agent));
  if (!listed.includes(origin) && !isLoopback(new URL(url).hostname)) throw refuse(`${origin} is not on this machine and not on the journey's allow-list`);
  return { origin, allowed: [...new Set([origin, ...listed])] };
}

/** Whether a host is a private-network address by name (10/8, 172.16/12, 192.168/16, 169.254/16, fc00::/7, fe80::/10). */
function isPrivate(hostname) {
  const host = String(hostname).toLowerCase();
  if (/^\[(f[cd]|fe[89ab])[0-9a-f]*:/.test(host)) return true;
  const [a, b] = host.split('.').map(Number);
  return /^\d{1,3}(\.\d{1,3}){3}$/.test(host) && (a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 169 && b === 254));
}

/**
 * Whether a host is near by any other name: a trailing dot, 0.0.0.0/8, 100.64/10, an IPv6 address under `::` (none, this
 * machine, an IPv4 one inside), a name only a local network gives, or one of a single word.
 */
function isNear(hostname) {
  const host = hostname.toLowerCase().replace(/\.+$/, '');
  if (host.startsWith('[')) return host.startsWith('[::');
  if (!host.includes('.') || /\.(local|test|lan|internal)$/.test(host)) return true;
  const [a, b] = host.split('.').map(Number);
  return isLoopback(host) || isPrivate(host) || (/^\d{1,3}(\.\d{1,3}){3}$/.test(host) && (a === 0 || (a === 100 && b >= 64 && b <= 127)));
}

/**
 * Whether the person may be asked to let a walk go to `url`: a web address on another origin, not one of our own
 * pages, and not on this machine or a private network (unless it is already allowed). `opened`: the walk is in a tab of
 * its own, where no other way to name such a host is asked about either.
 */
export function askable(url, allowed, opened = false) {
  const origin = webOrigin(url);
  if (!origin || allowed.includes(origin) || isOwnPage(url)) return false;
  const { hostname } = new URL(url);
  if (opened && isNear(hostname)) return false;
  return !isLoopback(hostname) && !isPrivate(hostname);
}

/**
 * What one Yes to another site lets a walk do: at most this many sites besides the start, and this many questions in
 * all. A contract with the web app, which says the first to the persona.
 */
export const MAX_OTHER_SITES = 8;
export const MAX_SITE_QUESTIONS = 12;
/** Only a move this soon after the walk's own click or key is the walk's doing, so only then is the person asked. */
export const ASK_AFTER_INPUT_MS = 10_000;

/**
 * The origins one site is, for a question: its host with and without `www.`, on the scheme asked for and on https. One
 * Yes or No covers them all, so a redirect from http to https, or to `www.`, does not ask again.
 */
export function siteOrigins(origin) {
  const { protocol, hostname, port } = new URL(origin);
  const bare = hostname.replace(/^www\./, '');
  // An address by number has no `www.` form.
  const hosts = /^[\d.]+$|^\[/.test(bare) ? [bare] : [bare, `www.${bare}`];
  const schemes = protocol === 'https:' ? ['https:'] : [protocol, 'https:'];
  return schemes.flatMap((scheme) => hosts.map((host) => new URL(`${scheme}//${host}${port ? `:${port}` : ''}`).origin));
}

/** Whether the top-level document may be at `url`. A blob the site made is the site's; nothing else without an origin is. */
export function onSite(url, allowed, agent = false) {
  try {
    const parsed = new URL(url);
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:' && parsed.protocol !== 'blob:') return false;
    if (isOwnPage(parsed.protocol === 'blob:' ? parsed.origin : url, agent)) return false;
    return allowed.includes(parsed.origin);
  } catch {
    return false;
  }
}

/** Where a tab is before it has gone anywhere, or after a load failed: nowhere, so not somewhere else. */
const NOWHERE = /^(about:blank|chrome-error:\/\/)/;
export const stillHome = (url, allowed, agent = false) => !url || NOWHERE.test(url) || onSite(url, allowed, agent);

const OTHER_TAB = ['tabId', 'tab', 'targetId', 'target', 'sessionId', 'windowId', 'frameId', 'contextId'];
/** The key by which a request names a tab, a frame or a session other than the walk's own, if it has one. */
export const namesAnotherTab = (req) => OTHER_TAB.find((key) => Object.hasOwn(req, key)) ?? null;

/** Throws `NotAllowed` for a request that names where to act: an op acts on the walked tab and nowhere else. */
export function onlyThisTab(req) {
  const key = namesAnotherTab(req);
  if (key) throw refuse(`an op acts on the journey's tab only; this one names a ${key}`);
}

/** The methods that only read. Any other asks a server to change something. */
const READS = ['GET', 'HEAD', 'OPTIONS'];

/**
 * What to do with a request the tab is held on: `continue`; `block` for a top-level document off the site (aborted,
 * and told); `refuse` for a request that would change something on an origin that is not `writable` (failed,
 * untold: pages send these all the time, to counters and the like). The walk's own site may be written to: a walk
 * exists to add, change and delete there. Another site the person let it go to is only looked at. A frame's documents
 * and reads are its own.
 */
export function verdict(paused, mainFrame, allowed, writable = allowed, agent = false) {
  const url = paused.request?.url;
  // The person's own agent on our staging app: a refused page is refused whatever asks for it and however, a read, a
  // frame or a script's GET as much as a write (some of its GETs act: sign out, open a billing portal).
  if (agent && onStagingApp(url) && (isOwnPage(url, true) || (!reads(paused) && readOnly(url)))) return paused.resourceType === 'Document' && paused.frameId === mainFrame ? 'block' : 'refuse';
  const writes = !reads(paused) && !(writable.includes(webOrigin(url)) && !isOwnPage(url, agent));
  // A form sent from the top of the page is a write too.
  if (paused.resourceType === 'Document' && paused.frameId === mainFrame) return onSite(url, allowed, agent) && !writes ? 'continue' : 'block';
  return writes ? 'refuse' : 'continue';
}

/**
 * A Claude artifact is a frame on an address of its own, in Claude's page. When that address no longer knows the
 * person (it answers 403), Claude's page posts it a fresh pass at `ARTIFACT_PASS`; refused, the frame loads over and
 * over until the page says the artifact took too long (measured 1 Jan 2027). So that one way is open while a walk
 * drives: from Claude's page itself, to that path, on an artifact's frame it holds.
 */
export const ARTIFACT_PAGE = 'https://claude.ai';
export const ARTIFACT_PASS = '/_t';
export const isArtifactHost = (host) => /^[a-z0-9-]+\.frame\.claudeusercontent\.com$/.test(host ?? '');

/** Whether a held request only reads. */
export const reads = (paused) => READS.includes(String(paused.request?.method ?? 'GET').toUpperCase());

/* ------------------------------ on the tab ------------------------------ */

/**
 * Arms the guard on a tab the debugger has just attached to, before the tab has gone anywhere. `send` is a debugger
 * command on that tab. From here every document it asks for waits for {@link held}.
 */
export async function arm(send) {
  // Every request, not only documents: a write to another origin is caught as it is asked.
  await send('Fetch.enable', { patterns: [{ urlPattern: '*', requestStage: 'Request' }] });
  await send('Page.setInterceptFileChooserDialog', { enabled: true });
  // A frame Chrome runs in a process of its own comes to the walk as a target of its own, waiting before it runs, so
  // the guard is on it first (driver.js `frameAttached`, REN-3192). A Chrome that won't hand them over walks nothing:
  // the walk doesn't start, as for any part of the guard it can't put on (cross-model read).
  await send('Target.setAutoAttach', FRAME_TARGETS);
}

/** Frames in a process of their own, and nothing else, held at their start until the guard is on them. */
export const FRAME_TARGETS = { autoAttach: true, waitForDebuggerOnStart: true, flatten: true, filter: [{ type: 'iframe' }, { exclude: true }] };

/**
 * Answers one held request, always: let through, or aborted. A request this cannot judge is aborted. `refused` hears
 * the address before the abort is sent, so whoever asked for the navigation knows why it failed by the time it does.
 * `holding`: writes are held, so a write is refused (a 409) even where the guard would let it go.
 * Resolves to what became of the request: `continued`, `held`, `refused` or `gone`.
 */
export async function held(send, paused, mainFrame, allowed, writable, refused, holding = false, agent = false) {
  let answer = 'block';
  try { answer = verdict(paused, mainFrame, allowed, writable, agent); } catch { /* unreadable: refused */ }
  // The write hold: a write the guard would let through is held, untold, while writes are not open.
  if (holding && answer === 'continue' && !reads(paused)) answer = 'hold';
  const pass = answer === 'continue';
  if (answer === 'block') refused(String(paused.request?.url ?? '').slice(0, 500));
  // Aborted leaves the tab where it was: a form the top of the page sent stays on its page, not on Chrome's error page.
  const top = paused.resourceType === 'Document' && paused.frameId === mainFrame;
  try {
    if (pass) await send('Fetch.continueRequest', { requestId: paused.requestId });
    // A held write is refused as a server would refuse it: a page takes a network error for a blip and sends it again.
    else if (answer === 'hold' && !top) await send('Fetch.fulfillRequest', { requestId: paused.requestId, responseCode: HELD_STATUS, responseHeaders: refusal(paused), body: REFUSAL });
    else await send('Fetch.failRequest', { requestId: paused.requestId, errorReason: answer === 'block' || answer === 'hold' ? 'Aborted' : 'BlockedByClient' });
  } catch {
    // The request is already gone with its page (a newer navigation took its place while it was held).
    return 'gone';
  }
  return pass ? 'continued' : answer === 'hold' ? 'held' : 'refused';
}

/**
 * A held write's answer: 409, which none of the sign-in libraries a site is likely to use takes for signed out, nor
 * retries (Auth.js, Supabase, Firebase, Clerk and Auth0 sign out only on their own endpoints' answers; axios-auth-refresh
 * acts on 401 by default and is often widened to 403; axios-retry and ky retry neither 409 nor a POST). A 401 or 403
 * can sign the person out of their own app. The body says nothing of a walk.
 */
const HELD_STATUS = 409;
/** The body of a held write's refusal, base64 as `Fetch.fulfillRequest` takes it. */
const REFUSAL = btoa('Not saved.');
/** A refusal's headers: plain text, readable by a page on another of the walk's origins (CORS needs the origin named). */
function refusal(paused) {
  const headers = [{ name: 'Content-Type', value: 'text/plain; charset=utf-8' }];
  const asked = Object.entries(paused.request?.headers ?? {}).find(([name]) => name.toLowerCase() === 'origin')?.[1];
  if (asked && asked !== 'null') headers.push({ name: 'Access-Control-Allow-Origin', value: asked }, { name: 'Access-Control-Allow-Credentials', value: 'true' }, { name: 'Vary', value: 'Origin' });
  return headers;
}

/* ------------------------------ popups ------------------------------ */

const POPUP_WINDOW_MS = 2000;
const blank = (url) => !url || url === 'about:blank';

/**
 * Which new tabs are the walked tab's doing. The walked tab's own `Page.windowOpen` says a window is coming, and the
 * next tab within two seconds that is still empty, or already on that address, is it, whichever of the two Chrome
 * tells first. Chrome's `openerTabId` is the other sign, and only a sign: it names the tab that was in front, which
 * after one popup is not the walked tab (measured). A tab the person opens has an address of its own from the start
 * (a new tab page, a link they followed), so it is not taken for one.
 */
export function popupWatch(now = () => Date.now()) {
  let announced = [];
  let orphans = [];
  let claimed = [];
  const fresh = (list) => list.filter((entry) => now() - entry.at <= POPUP_WINDOW_MS);
  const matches = (tabUrl, url) => blank(tabUrl) || tabUrl === url;
  const take = (list, match) => { const at = list.findIndex(match); return at >= 0 ? list.splice(at, 1)[0] : null; };
  return {
    /** The walked tab said it is opening `url`. Returns a tab already seen that it explains (`id`, `url`), if any. */
    announce(url) {
      orphans = fresh(orphans);
      claimed = fresh(claimed);
      // Already closed on Chrome's word: this is the same popup, said second.
      if (take(claimed, (tab) => matches(tab.url, url))) return null;
      const seen = take(orphans, (tab) => matches(tab.url, url));
      if (seen) return seen;
      announced.push({ url, at: now() });
      return null;
    },
    /** A tab was created. Returns the address it was opened for when it is the walked tab's, else null. */
    created(tab, walkedTabId) {
      const url = tab.pendingUrl || tab.url || '';
      announced = fresh(announced);
      const said = take(announced, (entry) => matches(url, entry.url));
      if (said) return said.url;
      if (tab.openerTabId === walkedTabId) {
        claimed = [...fresh(claimed), { url, at: now() }];
        return blank(url) ? 'about:blank' : url;
      }
      // Not explained yet: the walked tab may still be about to say it opened this one.
      orphans = [...fresh(orphans), { id: tab.id, url, at: now() }];
      return null;
    },
  };
}

/* ------------------------------ downloads ------------------------------ */

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * Refuses a download the walked tab began: cancelled if it is still coming, its file removed if it already landed,
 * and its row taken out of Chrome's list. The tab's own event names the address; Chrome's list is asked for it.
 */
export async function refuseDownload(url, since = Date.now()) {
  for (let tries = 0; tries < 40; tries += 1) {
    const [item] = (await chrome.downloads.search({ url, orderBy: ['-startTime'], limit: 3 }).catch(() => []))
      .filter((found) => Date.parse(found.startTime) >= since - 5000);
    if (item) {
      await chrome.downloads.cancel(item.id).catch(() => undefined);
      const [now] = await chrome.downloads.search({ id: item.id }).catch(() => []);
      if (now?.state === 'complete' && now.exists) await chrome.downloads.removeFile(item.id).catch(() => undefined);
      await chrome.downloads.erase({ id: item.id }).catch(() => undefined);
      return true;
    }
    await sleep(50);
  }
  return false;
}
