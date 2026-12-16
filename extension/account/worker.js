// The account's half of the background worker: it answers the popup (popup/account.js), and nobody else, but for
// the walk's side panel, which may ask only whether this browser is signed in and to sign in. A message is taken only
// when Chrome itself says it came from one of this extension's popup pages (or its panel): never from a page, a
// content script or another extension. No answer ever carries a token: only whether the
// server takes sign-ins, whether this browser is signed in, the email, the personas' names, how a walk's start went,
// and how making or removing a persona went. A walk the person starts on their tab goes to the walks (walks/link.js)
// as the server's block and the tab's id alone. The welcome page (welcome.js) may ask one thing: to open the side panel.
import { keptNewer, newerFrom } from './update.js';
import { BUILD } from '../shared/build.js';
import { HOST_ALARM, addSite, admit, agentName, removeSite } from '../walks/agent.js';
import { adopt, agentJourneyToken, endAgentJourney, opensPanel, startAgentJourney } from '../walks/link.js';
import { openTabPanel } from '../walks/toolbar.js';
import { answersFrom, askJourney, askingJourney, continuesFrom, planned, withdrawJourney } from '../walks/control.js';
import { current, ready } from '../walks/store.js';
import { faceOf, isLive } from '../walks/view.js';
import { PRODUCTION, dialogOrigin, issuerAllowed, randomText } from './flow.js';
import { PLAN_ID, appOf, createSession, idbStore } from './session.js';
import { ALARM, answersFor, checkIns, continuesFor } from './waiting.js';
import { liveState, serveLive } from './live/worker.js';
import { serveLoop } from './live/loop.js';

const POPUP = chrome.runtime.getURL('popup/');
/** The ids the server's sign-in knows: the store's, and the one the manifest key pins for a copy loaded unpacked. */
const OUR_IDS = ['bdkgmiklpdmaojlpflclinlofgjfpabf', 'apffhogljdpdafpcjokfkgbcmhldjmpi'];
/** A development build (shared/build.js): only such a build may sign in to another server. */
const UNPACKED = BUILD.devHosts;

/** Whether a message came from this extension's own popup. */
export const fromPopup = (sender) => sender?.id === chrome.runtime.id && typeof sender.url === 'string' && sender.url.startsWith(POPUP);
const PANEL = chrome.runtime.getURL('walks/panel/');
/** What the side panel may ask: who is signed in, to sign in, and, signed in, the personas, the apps, to make or remove one of their own, a plan, the walk and History. */
const PANEL_ASKS = ['status', 'sign-in', 'sign-out', 'get-pro', 'personas', 'apps', 'create', 'remove', 'plan', 'walk', 'journeys'];
const fromPanel = (sender, account) => PANEL_ASKS.includes(account) && sender?.id === chrome.runtime.id && typeof sender.url === 'string' && sender.url.startsWith(PANEL);

let issuer = PRODUCTION;
const chosen = chrome.storage.local.get('accountServer').then(({ accountServer }) => {
  if (issuerAllowed(accountServer, UNPACKED)) issuer = accountServer;
}, () => undefined).then(() => session.recover()).catch(() => undefined);
// Signed in with Impeccable Pro, the toolbar icon opens the side panel rather than the popup: from the worker's start,
// by the server's word (`status`); out of its reach, by the sign-in kept on disk.
// Signed-out installs make zero network calls on worker cold start (MV3 wakes workers on every tab/navigation event).
// The worker's start is also a check-in for journeys an agent asked for (waiting.js).
void chosen.then(async () => {
  if (!(await session.signedIn().catch(() => false))) {
    admit(false);
    void agent.keep(false).catch(() => undefined);
    return;
  }
  const answer = await status();
  checkedIn(answer, { start: true });
}).catch(() => undefined);

const backoffKey = (at) => `meBackoff:${at}`;
const meBackoffStore = {
  async get(at) { return (await chrome.storage.session?.get(backoffKey(at)).catch(() => ({})))?.[backoffKey(at)] ?? null; },
  async set(at, value) { await chrome.storage.session?.set({ [backoffKey(at)]: value }).catch(() => undefined); },
  async clear(at) { await chrome.storage.session?.remove(backoffKey(at)).catch(() => undefined); },
};

const session = createSession({
  fetch: (...args) => fetch(...args),
  store: idbStore(),
  issuer: () => issuer,
  launch: (url) => chrome.identity.launchWebAuthFlow({ url, interactive: true }),
  redirectUri: chrome.identity.getRedirectURL('callback'),
  backoff: meBackoffStore,
});

/**
 * Journeys the person's own agent asked for, started with no question and no press on sites they always allow
 * (waiting.js). Only where the agent's own line is on (shared/build.js `agent`): the store build holds it, as it holds
 * the bridge, until REN-2053's Pro check. The list is the bridge's own (walks/agent.js `SITES_KEY`), exact origins.
 */
const SITES = 'agentSites';
const alwaysSites = async () => {
  const kept = (await chrome.storage.local.get(SITES).catch(() => ({})))[SITES];
  return Array.isArray(kept) ? kept.filter((origin) => typeof origin === 'string') : [];
};
const auto = BUILD.agent ? {
  // A walk under way would refuse a journey's hand-off (link.js `claim`); a waiting journey's own question in the side
  // panel gives way to one, so it is no walk.
  busy: async () => { await ready; return isLive(current()) && !askingJourney(); },
  sites: alwaysSites,
  allow: (origin) => addSite(origin),
  /**
   * `still()`: the check-in's word that this sign-in and server are still the ones it started under. A journey handed
   * over but not walked here (a walk under way, a block it may not take, signed out or switched meanwhile) answers
   * `refused`, which the check-in calls off and keeps calling off until the server hears.
   */
  async start(journey, still = () => true, once = null) {
    const at = issuer;
    // Taken before the server is asked to start it: a sign-out or a switch while that request is out (which ends agent
    // journeys first, link.js `endAgentJourney`) leaves this start unwanted, though it arrives after.
    const token = agentJourneyToken();
    const live = () => issuer === at && still() && token === agentJourneyToken();
    const started = await session.startWaiting(journey.id);
    if (!started.ok) return started;
    // Only a socket of the server that answered, as a walk of the person's own tab (`walk`).
    const socket = socketOf(at);
    if (!live() || !socket || typeof started.handoff?.socket !== 'string' || !started.handoff.socket.startsWith(`${socket}/api/outings/`)) return { ok: false, why: 'refused' };
    const taken = await startAgentJourney(JSON.stringify(started.handoff), started.sees, live, once).catch(() => null);
    return taken?.ok ? { ok: true } : { ok: false, why: 'refused' };
  },
  /**
   * The side panel's site question, for a journey waiting on a site not always allowed yet (waiting.js): asked for the
   * person's agent, whose list Always allow writes to.
   */
  ask: (origin) => askJourney(origin, agentName()),
  withdraw: withdrawJourney,
} : null;
const agent = checkIns({ session, chrome, issuer: () => issuer, auto });
// A Yes/No standing on a journey may be answered where it was started (chat or the terminal): the first answer wins.
// So may the person's word there that they signed in at the sign-in a walk is paused at: Continue, as in the panel.
if (auto) {
  answersFrom(answersFor({ session, chrome, issuer: () => issuer }));
  continuesFrom(continuesFor({ session, chrome, issuer: () => issuer }));
}
const live = serveLive({ session, chosen, signIn: () => ANSWERS['sign-in']() });
// Live via Loop (REN-2916): only where Loop is installed and the person's designer is bound. Why it stays quiet otherwise
// is said by the pill in the page (REN-3110); a build that can switch servers also hears which Loop is installed.
const loop = serveLoop({ session, chosen, issuer: () => issuer, live: () => liveState(session), start: live.start, notice: live.notice, probe: UNPACKED });
// A build without these permissions has no such APIs: the rest of the worker (the detector, walks) still starts.
chrome.alarms?.onAlarm.addListener((alarm) => { if (alarm.name === ALARM) void chosen.then(() => agent.checkIn()); });
// An agent's line to the CLI keeps this worker running, so a Pro that ended is heard of by re-checking periodically
// (throttled to every 10 minutes instead of every 1-minute local host retry, and skipped entirely when signed out).
const HOST_STATUS_EVERY_MS = 10 * 60_000;
const hostStatusKey = (at = issuer) => `hostStatusAt:${at}`;
let lastHostStatus = { at: null, ts: 0 };
const readHostStatusAt = async (at) => {
  if (lastHostStatus.at === at && lastHostStatus.ts > 0) return lastHostStatus.ts;
  const saved = (await chrome.storage.session?.get(hostStatusKey(at)).catch(() => ({})))?.[hostStatusKey(at)];
  const ts = Number.isFinite(saved) ? saved : 0;
  lastHostStatus = { at, ts };
  return ts;
};
const markHostStatusAt = async (at, ts) => {
  lastHostStatus = { at, ts };
  if (ts > 0) await chrome.storage.session?.set({ [hostStatusKey(at)]: ts }).catch(() => undefined);
  else await chrome.storage.session?.remove(hostStatusKey(at)).catch(() => undefined);
};
if (!UNPACKED) chrome.alarms?.onAlarm.addListener((alarm) => {
  if (alarm.name !== HOST_ALARM) return;
  void chosen.then(async () => {
    if (!(await session.signedIn().catch(() => false))) {
      admit(false);
      void agent.keep(false).catch(() => undefined);
      return;
    }
    const at = issuer;
    const prev = await readHostStatusAt(at);
    if (Date.now() - prev < HOST_STATUS_EVERY_MS) return;
    await status();
  }).catch(() => undefined);
});
/** Signed in with Pro, by the server's word now: true, false, or null when it is not known (out of reach). */
const proOf = (answer) => (answer.signedIn === false || answer.pro === false ? false : answer.signedIn === true && answer.pro === true ? true : null);
/** A check-in for an `answer` that says signed in with Pro (waiting.js). */
const checkedIn = (answer, how) => { if (proOf(answer) === true) void agent.checkIn(how); return answer; };

/** Whether the account signed in had Pro at the last clear answer: null signed out, or not known. */
let hadPro = null;
/** Whether a sign-out is under way, and the account in use by number: an answer from before either lets no agent in. */
let leaving = false;
let era = 0;
/** What the popup is told of the account. */
async function status() {
  const from = era;
  const at = issuer;
  const answer = await account();
  const signedIn = await session.signedIn().catch(() => false);
  if (signedIn && issuer === at && from === era) void markHostStatusAt(at, Date.now());
  const pro = signedIn ? proOf(answer) : null;
  void agent.keep(signedIn ? pro : false).catch(() => undefined);
  // The person's own agent over the CLI (walks/agent.js): only with Pro, and not while the server says sign-in is off.
  if (!leaving && from === era) admit(!signedIn || (answer.available === false && !answer.undecided) ? false : pro);
  // Pro bought while signed in: its welcome page, as after a first sign-in with Pro (once, `welcomeSeen`).
  if (hadPro === false && pro === true) void welcome(answer);
  if (pro !== null || !signedIn) hadPro = pro;
  // A kept sign-in is said even while the server is out of reach, so it can still be signed out.
  const said = answer.ok && answer.signedIn === undefined && signedIn ? { ...answer, signedIn } : answer;
  // Never held up by it: a slow answer is told on the next status, from where it was kept (Greptile on #1961).
  const update = await Promise.race([newerOut().catch(() => null), new Promise((done) => { setTimeout(() => done(null), NEWER_WAIT_MS); })]);
  return update ? { ...said, update } : said;
}

/**
 * A newer version for a copy Chrome won't update (account/update.js): the store build loaded unpacked from the app's
 * download, never a developer's build or a store install. Asked of the account server at most every six hours; the
 * panel says it in one line.
 */
const NEWER_EVERY_MS = 6 * 60 * 60 * 1000;
/** How long a status waits for the check before answering without it. */
const NEWER_WAIT_MS = 1500;
/**
 * Kept in chrome.storage.local, per server, so a worker Chrome stopped and started again doesn't ask again within six
 * hours; one check at a time, shared by every caller; an answer that didn't come keeps the last one (Greptile on #1961).
 */
const NEWER_KEY = 'updateCheck';
let checking = null;
function newerOut() {
  if (UNPACKED) return Promise.resolve(null);
  checking ??= (async () => {
    try {
      const self = await Promise.resolve(chrome.management?.getSelf?.()).catch(() => null);
      if (self?.installType !== 'development') return null;
      const at = issuer;
      const kept = (await chrome.storage.local.get(NEWER_KEY).catch(() => ({})))[NEWER_KEY];
      const ours = kept?.issuer === at ? kept : null;
      // The server's answer is kept, and weighed against the version installed now at every read: a copy updated in place
      // since then is told nothing about the version it already is (Greptile on #1961).
      const said = (latest) => newerFrom(latest, chrome.runtime.getManifest().version, siteOf(at), at);
      const fresh = keptNewer(ours, { issuer: at, now: Date.now(), every: NEWER_EVERY_MS, version: chrome.runtime.getManifest().version, site: siteOf(at) });
      if (fresh !== undefined) return fresh;
      const latest = await fetch(`${at}/extension/v1/latest`, { credentials: 'omit' }).then((r) => (r.ok ? r.json() : null)).catch(() => null);
      if (latest === null) return ours ? said(ours.latest) : null;
      await chrome.storage.local.set({ [NEWER_KEY]: { issuer: at, at: Date.now(), latest } }).catch(() => undefined);
      return said(latest);
    } finally {
      checking = null;
    }
  })();
  return checking;
}

const noAppKey = (at = issuer) => `noApp:${at}`;
const clearNoApp = (at = issuer) => chrome.storage.local.remove(noAppKey(at)).catch(() => undefined);

async function account() {
  await chosen;
  session.retry();
  const at = issuer;
  const from = era;
  const server = UNPACKED ? { server: at, unpacked: true } : {};
  // `undecided`: the server was not heard in time, so sign-in is not known to be off, and the panel asks again.
  const offered = await session.available();
  if (offered !== true) return { ok: true, available: false, ...(offered === null ? { undecided: true } : {}), ...server };
  const same = () => !leaving && issuer === at && from === era;
  if (!(await session.signedIn())) {
    if (same()) await clearNoApp(at);
    return { ok: true, available: true, signedIn: false, ...((await session.reviewerOffered()) ? { reviewer: true } : {}), ...server };
  }
  const me = await session.me();
  if (me) {
    if (same()) {
      if (me.noApp) await chrome.storage.local.set({ [noAppKey(at)]: true }).catch(() => undefined);
      else await clearNoApp(at);
    }
    return { ok: true, available: true, signedIn: true, email: me.email, pro: me.pro, ...(me.planLine ? { planLine: me.planLine } : {}), ...(me.noApp ? { noApp: true } : {}), ...server };
  }
  const signedIn = await session.signedIn();
  if (!signedIn) {
    if (same()) await clearNoApp(at);
    return { ok: true, available: true, signedIn: false, ...server };
  }
  // /me couldn't be read while still signed in (e.g., a temporary 5xx): keep the last confirmed reviewer state for this
  // server so the panel doesn't bring back clickable app links until a fresh read or account change (Greptile on #2014).
  const keptNoApp = same() && (await chrome.storage.local.get(noAppKey(at)).catch(() => ({})))[noAppKey(at)] === true;
  return { ok: true, available: true, signedIn: true, ...(keptNoApp ? { noApp: true } : {}), ...server };
}

/** The website paired with the account server `at`: a fixed pair, as walks/handoff.js holds it too. */
function siteOf(at) {
  const url = new URL(at);
  if (url.hostname === 'api.localhost') return `http://localhost${url.port ? `:${url.port}` : ''}`;
  return { 'api.impeccable.style': 'https://impeccable.reviews', 'api.impeccable-staging.style': 'https://impeccable-staging.style' }[url.hostname] ?? null;
}
/** The socket's origin for a walk the account server `at` starts: its website's, over a socket. */
const socketOf = (at) => siteOf(at)?.replace(/^http/, 'ws') ?? null;

/** After the first sign-in with Impeccable Pro, its welcome page, on the app host paired with the server signed in to; once (`welcomeSeen`). */
async function welcome(answer) {
  const app = answer.signedIn === true && answer.pro !== false && siteOf(issuer) ? dialogOrigin(issuer) : null;
  if (!app || (await chrome.storage.local.get('welcomeSeen').catch(() => ({}))).welcomeSeen) return answer;
  await chrome.storage.local.set({ welcomeSeen: true }).catch(() => undefined);
  void chrome.tabs.create({ url: `${app}/pro/welcome`, active: true }).catch(() => undefined);
  return answer;
}
/** The welcome page's button (welcome.js) opens the panel as our outing page's does: on the server's app host (or legacy site) alone. */
const isWelcomePage = (url) => { try { const at = new URL(url); return (at.origin === dialogOrigin(issuer) || at.origin === siteOf(issuer)) && /^\/pro\/welcome\/?$/.test(at.pathname); } catch { return false; } };
opensPanel(isWelcomePage);

/** The presets' ids, as popup/words.js lists them (that file is the popup's alone): the server holds each one's card. */
const PRESETS = ['ines', 'kofi', 'priya', 'tomasz', 'hana', 'noor'];
const TASK_MAX = 2000;

/**
 * A walk of the tab the person is on: the tab must be a web page, and then the server is asked. What the server
 * answers goes to the walks; the popup hears only how it went. `panel`: whether the side panel opened on the click.
 */
/** The walk asked for, checked: `{ body, tab }`, or `{ why }`. */
async function asked({ persona, task, tabId }) {
  const kind = ['own', 'mine'].find((key) => typeof persona?.[key] === 'string' && persona[key]);
  // An app persona's app goes with its slug (slugs repeat across apps), to a server that says it takes it.
  // A default (`default:robert`) and an app persona from an older list have none.
  const app = kind === 'own' ? appOf(persona.app) : null;
  const ref = PRESETS.includes(persona?.preset) ? { preset: persona.preset } : kind ? { [kind]: persona[kind], ...(app && (await takes('ownApp')) ? { app } : {}) } : null;
  const goal = typeof task === 'string' ? task.trim() : '';
  if (!ref || !goal || goal.length > TASK_MAX || !Number.isInteger(tabId)) return { why: 'failed' };
  const tab = await chrome.tabs.get(tabId).catch(() => null);
  if (!/^https?:\/\//.test(tab?.url ?? '') || tab.url.length > 2048) return { why: 'tab' };
  return { body: { persona: ref, task: goal, url: tab.url } };
}

/** A short plan of the walk, for the person to approve in the side panel before it starts. */
async function plan(message) {
  const ask = await asked(message);
  if (!ask.body) return { ok: false, why: ask.why };
  // `early`: asked as the person paused writing, before they sent it (panel.js `askEarly`): the server counts the unused ones.
  const planned = await session.planWalk(ask.body, { early: message.early === true });
  // The width the walk will run at: the one picked, unless this server's word on widths was never heard (`takesWidths`).
  return planned.ok && Object.hasOwn(SERVER_DEVICE, message.device) ? { ...planned, width: (await takesWidths()) === null ? 'desktop' : message.device } : planned;
}

/** Who walks, as the side panel picked them: a name, and the face sheet when there is one (session.js `faceOf`, a `data:` picture). */
const walkerOf = (who) => (typeof who?.name === 'string' && who.name ? { name: who.name.slice(0, 120), face: faceOf(who.face) } : null);

/** The width the side panel picked, as the server names it (walks/driver.js `DEVICES`); none is the tab as it is. */
const SERVER_DEVICE = { phone: 'mobile', tablet: 'tablet' };
/** A persona's own device, as the server names it: a computer is said too, where a walk's width leaves it out. */
const MAKE_DEVICE = { desktop: 'desktop', ...SERVER_DEVICE };

/**
 * Whether the server in use takes a walk's width (`widths` on /me), an app persona's app (`ownApp`), or a new persona's
 * device and disability (`ownTraits`): its answer now, else the last it gave, kept per server; null when it never
 * answered. A walk then runs at Desktop rather than at a width it could not file.
 */
const TAKES = ['widths', 'ownApp', 'ownTraits'];
async function takes(field) {
  const me = await session.me().catch(() => null);
  if (me) { await chrome.storage.local.set(Object.fromEntries(TAKES.map((one) => [`${one}:${issuer}`, me[one]]))).catch(() => undefined); return me[field]; }
  const kept = (await chrome.storage.local.get(`${field}:${issuer}`).catch(() => ({})))[`${field}:${issuer}`];
  return typeof kept === 'boolean' ? kept : null;
}
const takesWidths = () => takes('widths');

async function walk({ plan: approved, walker, ...message }, panel = Promise.resolve(false)) {
  const ask = await asked(message);
  if (!ask.body) return { ok: false, why: ask.why };
  if (approved !== undefined && !PLAN_ID.test(approved)) return { ok: false, why: 'failed' };
  // A walk under way would refuse this one's hand-off (link.js `adopt`): refused before the server makes an outing that
  // nothing would come for.
  await ready;
  if (isLive(current())) return { ok: false, why: 'failed' };
  const at = issuer;
  // Told only to a server that says it takes it: an older one refuses a key it does not know. The tab is laid
  // out at the width either way (link.js `adopt`).
  const widths = Object.hasOwn(SERVER_DEVICE, message.device) ? await takesWidths() : false;
  if (widths === null) message.device = 'desktop';
  const device = widths ? { device: SERVER_DEVICE[message.device] } : {};
  const started = await session.startWalk({ ...ask.body, ...(approved ? { plan: approved } : {}), ...device });
  if (!started.ok) return started;
  // The server made the outing: one refused here is called off at once, once, not waited for. Only on the server
  // that made it: one changed since has no such outing.
  const refused = () => { if (issuer === at) void session.cancelWalk(started.handoff.outing).catch(() => undefined); return { ok: false, why: 'failed' }; };
  const socket = socketOf(at);
  if (!socket || typeof started.handoff.socket !== 'string' || !started.handoff.socket.startsWith(`${socket}/api/outings/`) || issuer !== at) return refused();
  const taken = await adopt(JSON.stringify(started.handoff), message.tabId, message.device, message.sees).catch(() => null);
  if (!taken?.ok) return refused();
  // An approved plan approved its steps: the walk asks nothing mid-way, and its results wait behind the panel's button.
  planned(Boolean(approved));
  // After the hand-off, which forgot the last walk's (control.js `rearm`): this walk's page and walker only.
  await chrome.storage.session.set({ walkUrl: started.walkUrl ?? null, walker: walkerOf(walker) }).catch(() => undefined);
  return { ok: true, panel: await panel };
}

/**
 * Making a persona of the person's own: one at a time, in this worker, so a popup that closes does not stop it. Its
 * description and request id are kept in chrome.storage.session until the server makes it: a retry of the same
 * description, or a worker Chrome ended mid-way, sends the same id again, and the server answers with the persona it
 * made rather than a second. `open` marks one sent and not answered yet. The same words with another device or
 * disability are another persona (`picked`).
 */
let making = null;
const kept = () => chrome.storage.session.get('personaCreate').then(({ personaCreate }) => personaCreate ?? null, () => null);
async function create({ description, device, disability }) {
  const text = typeof description === 'string' ? description.trim() : '';
  if (text.length < 8 || text.length > 1500) return { ok: false, why: 'short' };
  // The device and disability picked in the panel; the server holds the disability to its own list.
  const picked = { ...(Object.hasOwn(MAKE_DEVICE, device) ? { device: MAKE_DEVICE[device] } : {}), ...(typeof disability === 'string' && /^[a-z-]{1,24}$/.test(disability) ? { disability } : {}) };
  const same = (one) => one?.description === text && JSON.stringify(one.picked ?? {}) === JSON.stringify(picked);
  if (making) return same(making) ? making.done : { ok: false, why: 'busy' };
  making = { description: text, picked, done: (async () => {
    try {
      const was = await kept();
      const requestId = same(was) ? was.requestId : randomText();
      await chrome.storage.session.set({ personaCreate: { description: text, picked, requestId, open: true } });
      // Told only to a server that says it takes them: an older one refuses a key it does not know, and makes the
      // persona from the words alone. The panel still shows what was picked.
      const traits = Object.keys(picked).length && await takes('ownTraits') === true ? picked : {};
      const made = await session.createPersona({ description: text, ...traits, requestId });
      await chrome.storage.session.set({ personaCreate: made.ok ? null : { description: text, picked, requestId, open: false } });
      return made;
    } finally {
      making = null;
    }
  })() };
  return making.done;
}

/**
 * The personas, and the description of one still being made (or sent and never answered), for the popup to wait on.
 * None: `signed-out` when no sign-in is kept any more (the server ended it), else `personas`.
 */
async function personas({ url, app, faceless }) {
  // `url`: the side panel's tab, by its origin alone (the server matches an app by host); `app`: one app's, from Make a persona.
  // `faceless`: the panel waiting for faces (its own personas', or defaults not drawn yet), by slug: only theirs are fetched.
  let origin = null;
  try { origin = /^https?:\/\//.test(url) ? new URL(url).origin : null; } catch { /* no address */ }
  const only = Array.isArray(faceless) ? { faceless: faceless.filter((slug) => typeof slug === 'string').slice(0, 10) } : {};
  const [list, was] = await Promise.all([session.personas({ ...(origin ? { url: origin } : {}), ...(app ? { app } : {}), ...only }), making ? null : kept()]);
  const creating = making?.description ?? (was?.open ? was.description : null);
  if (list) return { ok: true, personas: list, ...(creating ? { creating } : {}) };
  return { ok: false, why: (await session.signedIn().catch(() => true)) ? 'personas' : 'signed-out' };
}

const ANSWERS = {
  create,
  personas,
  async apps() { const apps = await session.apps(); return apps ? { ok: true, apps } : { ok: false, why: 'apps' }; },
  async journeys() { const journeys = await session.journeys(); return journeys ? { ok: true, journeys } : { ok: false, why: (await session.signedIn().catch(() => true)) ? 'journeys' : 'signed-out' }; },
  plan,
  async remove({ slug }) { return session.removePersona(slug); },
  walk,
  status,
  // `connected`: the side panel says "You're connected" once, even when the sign-in started in the popup, which the sign-in window closes.
  // `reviewer`: the store reviewer's sign-in, from Options' own link (the server shows its form only while switched on).
  async 'sign-in'({ reviewer } = {}) {
    const at = issuer;
    // Any channel to Loop was proved for the account before: it goes, and none opens until this one is settled.
    const resume = loop?.accountChanging();
    let done;
    try { done = await session.signIn({ reviewer: reviewer === true }); } finally { resume?.(); }
    if (!done.ok) {
      console.warn(`Impeccable: sign-in didn't finish (${done.why}) for ${chrome.runtime.id}`);
      // A copy with an id of its own (a store package loaded unpacked, which drops the key) is one no server lets in.
      return { ok: false, why: OUR_IDS.includes(chrome.runtime.id) ? done.why : 'copy' };
    }
    era += 1;
    await clearNoApp(at);
    await markHostStatusAt(at, 0);
    const answer = await status().then(checkedIn).then(welcome);
    if (answer.signedIn === true && answer.pro !== false) await Promise.resolve(chrome.storage.session?.set({ connected: true })).catch(() => undefined);
    return answer;
  },
  /** Get Pro: the pricing page's own link, on the website of the server signed in to (its checkout, after sign-in and terms). */
  async 'get-pro'() {
    const site = siteOf(issuer);
    if (!site) return { ok: false };
    await chrome.tabs.create({ url: `${site}/app/-/billing/checkout?start=1`, active: true }).catch(() => undefined);
    return { ok: true };
  },
  async 'sign-out'() {
    const at = issuer;
    // Before anything waits, every check-in and press still under way is no longer wanted (`forget` moves its generation
    // at once), then a journey their agent started ends: theirs alone (REN-3189, cross-model read).
    // Check-ins and presses stay off until the whole sign-out has finished, tokens included (cross-model read).
    // At once, before anything waits: an agent using this browser stops with the account.
    leaving = true;
    admit(false);
    let finished;
    const forgetting = agent.forget(new Promise((done) => { finished = done; }));
    try {
      await endAgentJourney().catch(() => undefined);
      const resume = loop?.accountChanging();
      try {
        await chrome.storage.local.remove('appForSite').catch(() => undefined); await clearNoApp(at); await markHostStatusAt(at, 0); await session.signOut(); await forgetting; await chrome.storage.session.set({ personaCreate: null });
      } finally { resume?.(); }
    } finally { leaving = false; era += 1; finished(); }
    return status();
  },
  /** Options' Remove on a site the person's agent may always use: through the list's one writer (walks/agent.js `removeSite`). */
  async 'forget-site'({ origin }) {
    if (typeof origin !== 'string') return { ok: false };
    await removeSite(origin);
    return { ok: true };
  },
  async server({ server }) {
    if (!issuerAllowed(server, UNPACKED)) return { ok: false, why: 'server' };
    // The new server takes effect at once: a sign-in that lands while the old server's state is cleared uses it.
    const moved = server !== issuer;
    // A journey their agent started belongs to the server it came from: check-ins under way are let go at once, and it
    // ends before the switch (REN-3189, cross-model read).
    let finished = () => {};
    const forgetting = moved ? agent.forget(new Promise((done) => { finished = done; })) : null;
    try {
      if (moved) await endAgentJourney().catch(() => undefined);
      const resume = loop?.accountChanging();
      issuer = server;
      if (moved) era += 1;
      try {
        await chrome.storage.local.set({ accountServer: server });
        if (moved) { hadPro = null; await markHostStatusAt(server, 0); await forgetting; await chrome.storage.local.remove('appForSite').catch(() => undefined); }
      } finally { resume?.(); }
    } finally { finished(); }
    return status().then(checkedIn);
  },
};

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (typeof message?.account !== 'string') return false;
  if (!fromPopup(sender) && !fromPanel(sender, message.account)) { respond({ ok: false, why: 'sender' }); return false; }
  if (!Object.hasOwn(ANSWERS, message.account)) { respond({ ok: false, why: 'unknown' }); return false; }
  // At once, while Chrome still counts the popup's click: whether the side panel opened is said in the answer.
  if (message.account === 'walk' && Number.isInteger(message.tabId)) {
    const panel = openTabPanel(message.tabId);
    void chosen.then(() => walk(message, panel)).then(respond, () => respond({ ok: false, why: 'failed' }));
    return true;
  }
  // Every answer is for the server chosen, once it is known: a worker Chrome just started reads it first.
  void chosen.then(() => ANSWERS[message.account](message)).then(respond, (error) => {
    console.warn(`Impeccable: ${message.account} failed`, error);
    respond({ ok: false, why: 'failed' });
  });
  return true;
});
