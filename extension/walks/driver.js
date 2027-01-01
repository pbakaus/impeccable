// The walk's driver: the one tab a walk has, and every op the socket may ask of it (the walk protocol). It
// decides nothing: the session engine on the other end does the thinking. worker.js holds the socket and answers;
// guard.js says where the tab may be and what it may start.
import { ARTIFACT_PAGE, ARTIFACT_PASS, ASK_AFTER_INPUT_MS, FRAME_TARGETS, MAX_OTHER_SITES, MAX_SITE_QUESTIONS, admit, isConsentPage, isOwnPage, arm, askable, held, isArtifactHost, onSite, onlyThisTab, popupWatch, reads, refuseDownload, siteOrigins, stillHome, webOrigin } from './guard.js';
import { COPY } from './panel/copy.js';
import { helpers, newDocument, noSecrets, pageWorld } from './page-helpers.js';
import { asksForPassword, isSignInPage, lookInPage, signingIn } from './signin.js';
import { seenAs } from './sight.js';
import { foundNone, intoStage, outOfStage, routeOf, stageBox, together } from './stage.js';
import { INSPECTS } from './inspect.js';
import { MASK_ONLY_RE, MAX_WALK_SECRETS, compileSecretMatcher, formatConsoleArgs, redactText, redactUrl, rememberSecret } from './redact.js';

/** Max buffered console errors / failed network requests per agent session. */
const LOG_CAP = 50;
const REQUEST_CAP = 500;

function pushCapped(list, entry) {
  list.push(entry);
  if (list.length > LOG_CAP) list.shift();
}

/** Whether a CDP Runtime execution context is an allowed default page world (never an isolated world or cross-origin frame). */
function allowedContext(tab, contextId) {
  if (!tab.contexts?.size || contextId === undefined) return Boolean(tab.url) && onSite(tab.url, tab.allowed, true);
  const ctx = tab.contexts.get(contextId);
  if (!ctx || !ctx.isDefault) return false;
  return Boolean(ctx.origin) && tab.allowed.includes(ctx.origin) && !isOwnPage(`${ctx.origin}/`, true);
}

function walkSecretStore(tab = walk) {
  return tab ? (tab.secretValues ??= new Set()) : null;
}

function allWalkSecrets(tab = walk) {
  if (!tab) return [];
  const settled = tab.secretValues;
  const live = tab.liveSecretByField;
  if (!settled?.size && !live?.size) return [];
  if (!live?.size) return [...settled];
  if (!settled?.size) return [...new Set(live.values())];
  return [...new Set([...settled, ...live.values()])];
}

function markSecretStoreFull(tab = walk) {
  if (!tab || tab.secretStoreFull) return;
  tab.secretStoreFull = true;
  tab.secretGen = (tab.secretGen ?? 0) + 1;
  tab.secretMatcher = null;
}

function learnWalkSecret(raw, tab = walk) {
  const store = walkSecretStore(tab);
  if (!store) return false;
  const res = rememberSecret(store, raw);
  if (res === 'full') {
    markSecretStoreFull(tab);
    return false;
  }
  if (res !== true) return false;
  tab.secretGen = (tab.secretGen ?? 0) + 1;
  tab.secretMatcher = null;
  return true;
}

function learnLiveWalkSecret(key, raw, settled, tab = walk) {
  if (!tab || typeof raw !== 'string') return false;
  const v = raw.replace(/\s+/g, ' ').trim();
  if (v.length > 2048 && !MASK_ONLY_RE.test(v)) {
    markSecretStoreFull(tab);
    return false;
  }
  const live = (tab.liveSecretByField ??= new Map());
  const prev = live.get(key);
  let changed = false;
  // Promote the previous live value if the field was cleared or replaced with an unrelated value (never spam keystroke prefixes).
  if (prev && (!v || (!v.startsWith(prev) && !prev.startsWith(v)))) {
    if (learnWalkSecret(prev, tab)) changed = true;
  }
  if (settled) {
    if (live.delete(key)) changed = true;
    if (prev && prev !== v && prev.startsWith(v)) {
      if (learnWalkSecret(prev, tab)) changed = true;
    }
    if (v.length >= 3 && !MASK_ONLY_RE.test(v)) {
      if (learnWalkSecret(v, tab)) changed = true;
    }
    if (changed) {
      tab.secretGen = (tab.secretGen ?? 0) + 1;
      tab.secretMatcher = null;
    }
    return changed;
  }
  // Keep the longest live value seen per field while backspacing so backspace-to-clear never forgets the full value.
  if (v && prev && prev.startsWith(v)) return changed;
  if (v.length < 3 || MASK_ONLY_RE.test(v)) {
    if (live.delete(key)) {
      tab.secretGen = (tab.secretGen ?? 0) + 1;
      tab.secretMatcher = null;
      return true;
    }
    return changed;
  }
  if (prev === v) return changed;
  if (!live.has(key) && live.size >= MAX_WALK_SECRETS) {
    markSecretStoreFull(tab);
    return false;
  }
  live.set(key, v);
  tab.secretGen = (tab.secretGen ?? 0) + 1;
  tab.secretMatcher = null;
  return true;
}

function walkMatcher(tab = walk) {
  if (!tab) return null;
  const vals = allWalkSecrets(tab);
  if (!vals.length) return null;
  return (tab.secretMatcher ??= compileSecretMatcher(vals));
}

/** Redacts any secret values remembered during the current walk from plain text (titles, dialogs, logs, errors). */
export function redactWalkText(raw, tab = walk) {
  if (typeof raw !== 'string' || !raw) return raw;
  if (tab?.secretStoreFull) return '(hidden)';
  const matcher = walkMatcher(tab);
  return matcher && !matcher.empty ? matcher.redact(raw) : raw;
}

/** Redacts any secret values remembered during the current walk from a URL. */
export function redactWalkUrl(raw, tab = walk) {
  if (typeof raw !== 'string' || !raw) return raw;
  if (tab?.secretStoreFull) return '(hidden)';
  const matcher = walkMatcher(tab);
  return matcher && !matcher.empty ? matcher.redact(raw) : raw;
}

/** Monotonic counter incremented whenever a new secret value is learned during the current walk. */
export const walkSecretGen = (tab = walk) => tab?.secretGen ?? 0;

/** Recursively redacts remembered walk secret values from strings, numbers, and object keys inside plain JSON-shaped output. */
export function redactWalkData(value, tab = walk, depth = 0, opts = { keys: true, numbers: true }) {
  if (value == null) return value;
  if (tab?.secretStoreFull) return '(hidden)';
  const matcher = walkMatcher(tab);
  if (!matcher || matcher.empty) return value;
  if (depth > 32) return '(hidden)';
  if (typeof value === 'string') return matcher.redact(value);
  if (opts.numbers !== false && typeof value === 'number' && Number.isFinite(value)) {
    const s = String(value);
    const next = matcher.redact(s);
    return next !== s ? next : value;
  }
  if (Array.isArray(value)) {
    let changed = false;
    const out = value.map((item) => {
      const next = redactWalkData(item, tab, depth + 1, opts);
      if (next !== item) changed = true;
      return next;
    });
    return changed ? out : value;
  }
  if (typeof value === 'object') {
    let changed = false;
    const out = {};
    for (const [k, v] of Object.entries(value)) {
      const nk = opts.keys !== false ? matcher.redact(k) : k;
      const next = redactWalkData(v, tab, depth + 1, opts);
      if (nk !== k || next !== v) changed = true;
      out[nk] = next;
    }
    return changed ? out : value;
  }
  return value;
}

/** Final op-aware reply scrub after all awaits (such as control.js signInNow): preserves Chrome integer IDs and fixed keys. */
export function redactWalkReply(req, out, tab = walk) {
  if (!out || typeof out !== 'object' || !tab) return out;
  const op = req?.op;
  if (op === 'evaluate') {
    if (tab.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to read the page safely');
    return {
      ...out,
      ...('value' in out ? { value: redactWalkData(out.value, tab) } : {}),
      ...(typeof out.unserializable === 'string' ? { unserializable: redactWalkText(out.unserializable, tab) } : {}),
    };
  }
  if (op === 'url') {
    return typeof out.value === 'string' ? { ...out, value: redactWalkUrl(out.value, tab) } : out;
  }
  if (op === 'inspect' || op === 'upload' || (op === 'measure' && req?.what === 'align')) {
    if (tab.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to read the page safely');
    return 'value' in out ? { ...out, value: redactWalkData(out.value, tab, 0, { keys: false, numbers: false }) } : out;
  }
  if (op === 'screenshot' || op === 'measure') {
    if (tab.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to picture the page safely');
    return out;
  }
  if (op === 'hear') {
    if (req?.what === 'tree' && out.value && typeof out.value === 'object') {
      if (tab.secretStoreFull) return { ...out, value: { nodes: [], frames: [], unavailable: true } };
      const tree = out.value;
      if (tree.unavailable) return out;
      return {
        ...out,
        value: {
          ...tree,
          nodes: Array.isArray(tree.nodes) ? redactTreeSnapshot(tree.nodes, tab) : tree.nodes,
          frames: Array.isArray(tree.frames) ? tree.frames.map(([id, inner]) => [id, Array.isArray(inner) ? redactTreeSnapshot(inner, tab) : inner]) : tree.frames,
        },
      };
    }
    if ((req?.what === 'console' || req?.what === 'network') && Array.isArray(out.value)) {
      return {
        ...out,
        value: out.value.map((entry) => (entry && typeof entry === 'object' ? {
          ...entry,
          ...(typeof entry.message === 'string' ? { message: redactWalkText(entry.message, tab) } : {}),
          ...(typeof entry.url === 'string' ? { url: redactWalkUrl(entry.url, tab) } : {}),
          ...(typeof entry.statusText === 'string' ? { statusText: redactWalkText(entry.statusText, tab) } : {}),
          ...(typeof entry.error === 'string' ? { error: redactWalkText(entry.error, tab) } : {}),
        } : entry)),
      };
    }
  }
  return out;
}

function clearWalkSecrets(tab) {
  if (!tab) return;
  tab.secretValues?.clear();
  tab.liveSecretByField?.clear();
  tab.secretByField?.clear();
  tab.secretStoreFull = false;
  tab.secretMatcher = null;
}

function recordConsole(tab, kind, text, sourceUrl, line) {
  if (!tab?.agent || blind(tab) || !text) return;
  if (tab.url && isOwnPage(tab.url, true)) return;
  const cleanMsg = redactWalkText(text, tab);
  const cleanUrl = sourceUrl ? redactWalkUrl(redactUrl(sourceUrl), tab) : '';
  const entry = { kind, message: cleanMsg, ...(cleanUrl ? { url: cleanUrl } : {}), ...(Number.isInteger(line) && line >= 0 ? { line: line + 1 } : {}), page: tab.url };
  pushCapped(tab.consoleErrors, entry);
}

function recordNetworkFailure(tab, { method, url, status, statusText, type, error }) {
  if (!tab?.agent || blind(tab) || !url) return;
  if (isOwnPage(url, true) || (tab.url && isOwnPage(tab.url, true))) return;
  const cleanUrl = redactWalkUrl(redactUrl(url), tab);
  if (!cleanUrl) return;
  const matcher = walkMatcher(tab);
  const entry = {
    method: String(method || 'GET').toUpperCase().slice(0, 16),
    url: cleanUrl,
    status: Number.isInteger(status) ? status : null,
    ...(statusText ? { statusText: redactText(statusText, 80, matcher) } : {}),
    ...(type ? { type: String(type).slice(0, 32) } : {}),
    ...(error ? { error: redactText(error, 120, matcher) } : {}),
    page: tab.url,
  };
  pushCapped(tab.networkFailures, entry);
}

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
/**
 * Cancels a held mouse press directly, bypassing `control.js`'s pause/takeover wait so a pause, takeover, or aborted
 * drag never leaves the mouse button held down. Sending `button: 'none', clickCount: 0` clears the press without
 * firing `mouseup` or `click`.
 */
export function releaseMouse(tab = walk) {
  const m = tab?.mouse;
  if (!m?.down || tab.lost) return Promise.resolve();
  m.down = false;
  return sendTo(tab.tabId, m.on?.session)('Input.dispatchMouseEvent', { type: 'mouseReleased', ...pointOf(m), button: 'none', buttons: 0, clickCount: 0 }).catch(() => undefined);
}
/**
 * The pointer's point for the target it is on: the window's, or the stage's own (`stageUnder`). Chrome makes a point sent
 * to a frame smaller by the page's zoom, as a page not made for phones is drawn on one, so it is made that much bigger.
 */
const pointOf = ({ x, y, on }) => (on ? { x: (x - on.x) / on.zoom, y: (y - on.y) / on.zoom } : { x, y });

export function fence() {
  fences += 1;
  // A press the person said Yes to never outlives walking: no confirm is accepted for it after this (`pressing`).
  if (walk) walk.saidYes = walk.pressing = null;
  // Writes opened for a deed close with it: whatever stops the walk walking settles that deed.
  shutWrites();
  // A held drag never outlives walking: cancel the press right away before the person touches the tab.
  void releaseMouse();
}

/**
 * The write hold: every write the tab sends is held, unless writes are open: by the server's `writes`, or
 * by the person's Yes to a deed ({@link letWrite}). The person drives once they took the tab over. Paused at a sign-in
 * (which a page can bring on itself, never a take-over), only what the tab sends soon after the person's own press or
 * key in it is theirs ({@link feelInput}): a page's timer or autosave stays held. A plain pause holds them as walking does.
 */
let driver = { by: null, since: 0 };
export function drivenBy(by) {
  // The tab was in the person's hands once: it stays theirs when the walk ends (`ownsTab`), whatever the view says by
  // then. How it first came to them is what the end screen says (`kept`).
  if (by !== null && walk) walk.handled ??= by;
  if (by !== driver.by) { driver = { by, since: Date.now() }; restoring = heldMayChange(); }
}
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
/** The other sites the person let the walk go to (`mayGo`), which it only looks at. */
const visited = (tab) => tab.allowed.filter((origin) => !tab.writable.includes(origin));
/**
 * Those of a free walk: what they start (a worker, a tab, a frame) writes nowhere, though the walk's own writes are held
 * nowhere. What their page itself sends is answered as it comes (`writesFreely`).
 */
export const onlyVisited = () => (walk?.free && walk.goes && driver.by !== 'takeover' ? visited(walk) : []);
/** How long after the tab left a site it only looks at that page and its frames may still be sending what they save. */
const LEAVING_MS = 2000;
const leaving = (tab) => Date.now() - (tab.leftAt ?? -Infinity) <= LEAVING_MS;
/**
 * The hosts of the frames seen on those sites, while the tab is on one or has just left it: Chrome lets go of a frame in
 * a process of its own before that frame's last requests, so only a network rule meets them. No longer than that, as the
 * walk's first site may hold a frame from the same host. `null` at any other time.
 */
export const lookedFrames = () => (walk && (lookOnly() || leaving(walk)) ? [...(walk.lookedHosts ?? [])] : null);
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
  if (lookOnly()) (tab.lookedHosts ??= new Set()).add(host);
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
/** A press the person said Yes to was not made (control.js): the writes its Yes opened close with it. */
export const closeWrites = () => shutWrites();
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

/**
 * A question's id (`q`): an answer given where the journey was started is taken only for the question that carries it
 * (control.js `consent`). The server names the questions it asks; the walk names those it raises itself, and says it.
 */
export const isAskId = (q) => typeof q === 'string' && /^[A-Za-z0-9_-]{8,40}$/.test(q);
export const askId = () => btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16)))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

/** Tells the other end, and whoever in here listens. */
export function say(message) {
  let clean = message;
  if (clean && typeof clean === 'object') {
    const nextUrl = typeof clean.url === 'string' ? redactWalkUrl(clean.url) : clean.url;
    const nextOrigin = typeof clean.origin === 'string' ? redactWalkUrl(clean.origin) : clean.origin;
    const nextMsg = typeof clean.message === 'string' ? redactWalkText(clean.message) : clean.message;
    const nextTitle = typeof clean.title === 'string' ? redactWalkText(clean.title) : clean.title;
    if (nextUrl !== clean.url || nextOrigin !== clean.origin || nextMsg !== clean.message || nextTitle !== clean.title) {
      clean = {
        ...clean,
        ...(nextUrl !== clean.url ? { url: nextUrl } : {}),
        ...(nextOrigin !== clean.origin ? { origin: nextOrigin } : {}),
        ...(nextMsg !== clean.message ? { message: nextMsg } : {}),
        ...(nextTitle !== clean.title ? { title: nextTitle } : {}),
      };
    }
  }
  if (!hush || TOLD_WHILE_HUSHED.has(clean.event)) through(hush && clean.url !== undefined ? { ...clean, url: '' } : clean);
  for (const heard of hooks.said) heard(clean);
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
 * always allows that it was taken on for (`granted`, its start first), or says yes to on the way (`mayGo`), where it
 * only looks. Never to this machine's other ports; it writes only on the sites it was taken on for (a deed the server
 * approved opens them, as on any journey), and is never filmed, so its pill and Stop stay in view.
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
/**
 * Whether the walk's tab goes when the walk ends, however it ends (done, Stop, the line dropping, the guard): a journey's
 * tab it opened for itself, whose result the replay holds. Never the person's own (`adopted`), nor the tab of their own
 * agent's session (`agent`), nor one the person took over or signed in on at any point: it is in their hands.
 */
const ownsTab = (tab) => !tab.adopted && !tab.agent && !tab.handled && driver.by === null;

/** No page can send its tab to an address that is not the web's (`chrome://`, a file): the person did, and is using it. */
const personOpened = (url, tab) => !stillHome(url, tab.allowed, tab.agent) && webOrigin(url) === null;

/** Whom to ask before a deed or another site (control.js): resolves to `yes`, `no`, or `void` when the walk stopped walking. */
let asker = async () => 'no';
export function onAsk(listener) { asker = listener; }

/**
 * Whether the walked tab may go to `url`, another site: only when the person says yes to it, which lets the walk visit
 * it for the rest of the journey, never change anything there (`writable`). Asked on the person's own tab, and in a tab
 * the walk opened where the server said it may (`goes`, `ops.open`). Asked only of a move the walk's own click or key
 * made, never while going back, paused or already asking, once per site, and only so many times (guard.js). A No is
 * kept: that site is refused unasked from then on. The other end hears the question and its answer before the move goes
 * on or fails.
 */
async function mayGo(url) {
  const tab = walk;
  const origin = webOrigin(url);
  if (!(tab?.adopted || tab?.goes) || !askable(url, tab.allowed, tab.goes) || tab.refused.has(origin) || tab.goingBack || tab.asking || tab.emptying || hush) return false;
  if (!(Date.now() - tab.lastInputAt <= ASK_AFTER_INPUT_MS) || tab.sites >= MAX_OTHER_SITES || tab.questions >= MAX_SITE_QUESTIONS) return false;
  tab.questions += 1;
  tab.asking = true;
  const q = askId();
  say({ event: 'asking', kind: 'go', origin, q });
  const said = await asker({ kind: 'go', what: new URL(url).host, q });
  tab.asking = false;
  say({ event: 'answered', kind: 'go', origin, said });
  if (walk !== tab || said === 'void') return false;
  if (said === 'no') { for (const one of siteOrigins(origin)) tab.refused.add(one); return false; }
  tab.sites += 1;
  tab.allowed.push(...siteOrigins(origin));
  // The network rules hold what the new site starts (its workers, its tabs) before its page loads (cross-model read).
  const at = fences;
  await heldMayChange();
  // Paused or taken over meanwhile, a journey's own tab stays where it is: its next click goes there unasked.
  if (walk !== tab || (tab.goes && fences !== at)) return false;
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

/**
 * Whether the walked tab is on a site the walk only looks at: another site the person let it go to. In a tab of the
 * walk's own, a sign-in the person is doing on a site they never said Yes to is not one.
 */
export const lookOnly = () => Boolean(walk?.goes ? onSite(walk.url, visited(walk)) : walk?.adopted && !stillHome(walk.url, walk.writable));

/** As {@link lookOnly}, for a walk in a tab of its own (`goes`): there a key or a page helper changes no field either. */
const looksOnlyHere = () => walk?.goes === true && lookOnly();

/**
 * Whether a free walk lets a page's write go to an origin that is not its own: never one a site it only looks at sends.
 * Judged by the page that sent it, as Chrome names it (`Origin`), and by its frame, not by where the tab is alone: a page
 * still sends some as it is left, which come once the tab has moved on. `target`: the frame target it came from, if one.
 */
function writesFreely(tab, params, target) {
  if (!tab.free) return false;
  const from = webOrigin(Object.entries(params.request?.headers ?? {}).find(([name]) => name.toLowerCase() === 'origin')?.[1]);
  if (tab.lookedAt?.has(target ?? params.frameId) || visited(tab).includes(from)) return false;
  // The first site's own, as it is left for another.
  if (tab.goes && !target && tab.writable.includes(from)) return true;
  // A page that names no origin (a sandboxed one) may be the one just left.
  return !lookOnly() && !(from === null && params.frameId === tab.mainFrame && leaving(tab));
}

/**
 * Where a frame of the walked tab is, kept while it is an artifact (by frame, its host) and forgotten once it goes
 * elsewhere or closes (no `url`): unlike `frameHosts`, which never forgets. Resolves once the network rules have it.
 */
function artifactAt(tab, frameId, url) {
  const host = hostOf(url);
  const now = isArtifactHost(host) ? host : undefined;
  const shown = (tab.artifacts ??= new Map());
  if (shown.get(frameId) === now) return restoring;
  if (now) shown.set(frameId, now); else shown.delete(frameId);
  restoring = heldMayChange();
  return restoring;
}
/** None is shown any more: the page they were on is gone, or the debugger that told of them is. */
function noArtifacts(tab) {
  if (!tab.artifacts?.size) return;
  tab.artifacts.clear();
  restoring = heldMayChange();
}
/** The artifacts Claude's own page shows right now, by host, while the walk is on it as its own site (guard.js `ARTIFACT_PAGE`). */
export const artifactHosts = () => (walk?.writable.includes(ARTIFACT_PAGE) && webOrigin(walk.url) === ARTIFACT_PAGE ? [...new Set(walk.artifacts?.values())] : []);
/** Whether a request is Claude's page opening an artifact it holds: its own script's POST of a pass, to that frame. */
const opensArtifact = (tab, params) => params.frameId === tab.mainFrame && ['XHR', 'Fetch'].includes(params.resourceType)
  && params.request?.method === 'POST' && artifactHosts().some((host) => params.request.url.split('?')[0] === `https://${host}${ARTIFACT_PASS}`);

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
  // Before any await, so what is heard of the frame later always has the last word. A target with no page yet says nothing.
  if (hostOf(targetInfo.url)) void artifactAt(tab, targetInfo.targetId, targetInfo.url);
  if (lookOnly()) (tab.lookedAt ??= new Set()).add(targetInfo.targetId);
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

/** A frame's target gone, with what was kept of it. */
function frameGone(tab, sessionId) {
  const own = tab.frameTargets?.get(sessionId);
  tab.frames?.delete(sessionId);
  tab.frameTargets?.delete(sessionId);
  // Not an artifact its frame has gone on to, nor one another target of that frame shows now.
  if (own && tab.artifacts?.get(own.targetId) === hostOf(own.url) && ![...tab.frameTargets.values()].some((other) => other.targetId === own.targetId)) void artifactAt(tab, own.targetId);
}

/** What a frame's own target says (`frameAttached`): only from one the guard is on. */
function frameEvent(sessionId, method, params) {
  const tab = walk;
  if (!tab) return;
  if (method === 'Target.attachedToTarget') { if (tab.frames?.has(sessionId)) void frameAttached(params); return; }
  if (method === 'Target.detachedFromTarget') { frameGone(tab, params.sessionId); return; }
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
      const writable = [...tab.writable, ...signIn, ...(writesFreely(tab, params, tab.frameTargets?.get(sessionId)?.targetId) ? [webOrigin(url)] : [])];
      const holds = holding(tab, Date.now());
      const atSignIn = driver.by === 'sign-in';
      // A frame inside it, before its page loads: its host joins the network rules first, as on the page.
      const ready = params.resourceType === 'Document' ? frameLoads(tab, url) : Promise.resolve();
      if (params.resourceType === 'Document' && params.frameId === tab.frameTargets?.get(sessionId)?.targetId) void artifactAt(tab, params.frameId, url);
      void ready.then(() => (walk !== tab || (tab.ending && !tab.emptying) ? undefined : held(sendTo(tab.tabId, sessionId), params, null, allowed, writable, (refused) => say({ event: 'blocked', what: 'frame', url: refused }), holds, tab.agent).then((became) => {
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
      if (root) { own.url = params.frame.url; void artifactAt(tab, own.targetId, own.url); }
      if (root && !heldAtSignIn && isSignInPage(params.frame?.url) && !signInButton(params.frame?.url)) spotted();
      break;
    }
    case 'Page.windowOpen':
      // A new tab the walk's own click in the frame opened on its site: the walked tab goes there, never the frame. The
      // new tab is closed as before (`chrome.tabs.onCreated`).
      fromNewTab(params);
      break;
  }
}

/**
 * The walk lets go of the tab, whoever ended it. The debugger is already off, or never coming back. `goes`: the walk's
 * own tab closes too (`ownsTab`, decided before the walk ended, and asked again here).
 */
async function letGo(tab, why, goes = false) {
  hush = false;
  // Taken over while the walk was ending: it is the person's after all.
  goes &&= ownsTab(tab);
  // However it ended (Cancel on Chrome's debugging bar too: Greptile on this PR), what the persona left typed is said,
  // unless the tab itself went. A tab closed here is still said: the page may save it as it unloads.
  if (why === 'target_closed') tab.leftTyped = [];
  else if (!tab.leftTyped) rememberTyped(tab);
  // A tab the walk opened that stays because the person had it: the end screen says so (control.js).
  tab.kept = !goes && why !== 'target_closed' && !tab.adopted && !tab.agent ? tab.handled ?? null : null;
  if (tab.grouped) await chrome.tabs.ungroup(tab.tabId).catch(() => undefined);
  // Told already of one that was emptied first (`emptied`): only the network rules, up until now, come down.
  if (tab.emptying) await heldMayChange(); else await tellClosed(why, tab);
  // Only the tab, and with it the group `open` made for it alone (Chrome drops a group left empty), never the journey's
  // page. No window comes to the front for it, and the person's tab in front stays in front.
  // Where it is now is read first: nothing watched it since the walk let go (Greptile on this PR).
  const at = goes ? await chrome.tabs.get(tab.tabId).catch(() => null) : null;
  if (at && !personOpened(at.pendingUrl || at.url, tab)) await chrome.tabs.remove(tab.tabId).catch(() => undefined);
}

async function tellClosed(why, tab) {
  for (const hook of hooks.closed) { try { await hook(why, tab); } catch { /* a listener's failure is its own */ } }
}

/** How long the blank page may take to come (`emptied`): past it the tab closes as it is. */
const EMPTY_MS = 2000;
/** What is still heard of a tab being emptied: what its guard answers. */
const GUARDED = new Set(['Fetch.requestPaused', 'Target.attachedToTarget', 'Target.detachedFromTarget', 'Page.frameAttached', 'Page.windowOpen']);

/**
 * A walk that ends and closes its own tab on a site it only looks at, or just after leaving one: the tab goes to a blank
 * page first and stays guarded for the moments what the page saves as it is left may take (`LEAVING_MS`), as nothing
 * holds a tab that closes (measured: a tab's last requests carry no tab a network rule could name). Nothing for any
 * other ending. The journey is over from its start: the panel is told at once, `walk.url` stays the page it ended on, and
 * nothing of the blank page is told. An end that comes meanwhile waits for the same one.
 */
function emptied(tab, why, goes) {
  if (tab.emptying || !goes || !ownsTab(tab) || tab.lost || !(lookOnly() || leaving(tab))) return tab.emptying;
  return (tab.emptying = (async () => {
    await tellClosed(why, tab);
    if (lookOnly()) {
      const blank = new Promise((resolve) => { tab.blank = resolve; });
      const asked = sendTo(tab.tabId)('Page.navigate', { url: 'about:blank' });
      if (!(await within(Promise.all([asked, blank]), EMPTY_MS, 'slow').catch(() => null))) return;
      tab.leftAt = Date.now();
    }
    while (walk === tab && !tab.lost && leaving(tab)) await sleep(20);
  })());
}

/** An event of a tab being emptied: whether the guard is to answer it. No page loads there any more. */
function emptying(tab, { sessionId }, method, params) {
  const to = sendTo(tab.tabId, sessionId);
  if (method === 'Page.frameNavigated' && !sessionId && !params.frame.parentId) tab.blank?.(true);
  // "Leave this page?" would keep the tab where it is.
  if (method === 'Page.javascriptDialogOpening') to('Page.handleJavaScriptDialog', { accept: params.type === 'beforeunload' }).catch(() => undefined);
  if (method === 'Fetch.requestPaused' && params.resourceType === 'Document') { to('Fetch.failRequest', { requestId: params.requestId, errorReason: 'Aborted' }).catch(() => undefined); return false; }
  return GUARDED.has(method);
}

/** How long the tab's page may take over what is asked of it as the walk lets go (`farewell`). */
const FAREWELL_MS = 2000;
/**
 * What the walk asks of its tab as it lets go. A page that stopped answering (a script that never ends, a print box)
 * answers none of it, and must not keep the walk: every later journey would be refused its tab. What it still owes then
 * goes as the debugger leaves.
 */
const farewell = (work) => within(work, FAREWELL_MS, 'slow').catch(() => undefined);

/** Ends the walk from in here: the debugger leaves at once (`emptied` aside), and the other end is told why. */
export async function endWalk(told, why, { tidy = false } = {}) {
  const tab = walk;
  if (!tab) return;
  const goes = ownsTab(tab);
  rememberTyped(tab);
  tab.ending = true;
  if (tidy) for (const hook of hooks.closing) await farewell((async () => hook(tab))());
  if (walk !== tab) return;
  const slower = emptied(tab, why, goes);
  if (slower) {
    say({ ...told, writes: writesOf(tab) });
    await slower;
    if (walk !== tab) return;
  }
  walk = null;
  clearWalkSecrets(tab);
  await farewell(Promise.all([unsize(tab), unhook(tab)]));
  await chrome.debugger.detach({ tabId: tab.tabId }).catch(() => undefined);
  if (!slower) say({ ...told, writes: writesOf(tab) });
  await letGo(tab, why, goes);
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
const SECRET_SEEN = '__impeccableWalkSecret';
function feelInput(binding, secretBinding) {
  if (globalThis.__impeccableWalkFeels) return;
  globalThis.__impeccableWalkFeels = true;
  for (const type of ['pointerdown', 'keydown']) addEventListener(type, (event) => { if (event.isTrusted) globalThis[binding]?.(type); }, { capture: true, passive: true });
  const NON_TEXT = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i;
  const ORDINARY_TYPES = new Set(['email', 'url', 'search']);
  const ORDINARY_NAME_RE = /\b(?:email|e\s*mail|username|user\s*name|phone|mobile|telephone|search|address|street|city|zip|postal|first\s*name|last\s*name|full\s*name|company|website|url)\b/;
  const NON_OTP_NUM_RE = /\b(?:zip|postal|year|month|day|qty|quantity|amount|price|age|count|width|height|port|phone|mobile|email|address|street)\b/;
  const CODE_HINT_RE = /\b(?:code|otp|pin|token|key|secret|pass|cvv|cvc|csc|2fa|mfa|totp|verify|verification|digit|auth)\b/;
  const DIGIT_PAT_RE = /^\^?(?:\\d|\[0-9\]|\[0-9a-zA-Z\]|\.)(?:\{1\}|\*|\+)?\$?$/;
  const SEP_BLOCK_RE = /^(?:H[1-6]|LEGEND|HR|FIELDSET)$/;
  const SECRET_RE = /\b(?:pass\s*word|pass\s*phrase|pass\s*code|passwd|pwd|card\s*(?:number|num|no)|cc\s*(?:num(?:ber)?|no|code|exp(?:ir(?:y|ation))?|cvv|cvc|csc)|credit\s*card|debit\s*card|payment\s*card|card\s*expir(?:y|ation)|expir(?:y|ation)\s*(?:date|month|year)|card\s*security|security\s*code|cvv2?|cvc2?|csc|cardholder|one\s*time\s*(?:code|pass(?:word|code)?)|otp|2fa|mfa|totp|verification\s*code|auth(?:entication|orization)?\s*code|login\s*code|sign\s*in\s*code|confirmation\s*code|recovery\s*code|backup\s*code|(?:email|phone|mobile|sms|text)\s*code|pin\s*(?:code|number)|security\s*pin|enter\s*(?:your\s*)?pin|api\s*key|secret\s*key|access\s*token|auth\s*token|bearer\s*token|private\s*key|client\s*secret|webhook\s*secret|signing\s*secret|recovery\s*key|seed\s*phrase|social\s*security|ssn|tax\s*id|routing\s*number|bank\s*account(?:\s*number)?|iban)\b|passw/;
  const EXACT = new Set(['pin', 'cc', 'ccv', 'cid', 'cvn', 'pan', 'cvv', 'cvc', 'otp', 'ssn', 'iban']);
  const norm = (s) => String(s ?? '').normalize('NFKC').replace(/([a-z])([A-Z])/g, '$1 $2').replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  const matchesSecret = (s) => { const n = norm(s); return Boolean(n) && (EXACT.has(n) || SECRET_RE.test(n)); };
  const refAttrText = (node, refAttr) => {
    const out = [];
    const root = node.getRootNode?.();
    for (const id of String(node.getAttribute?.(refAttr) ?? '').trim().split(/\s+/)) {
      const ref = id && (root?.getElementById?.(id) ?? document.getElementById?.(id));
      if (ref) out.push(ref.textContent ?? '');
    }
    return out;
  };
  const closestGroup = (el) => {
    for (let cur = el; cur;) {
      const hit = cur.closest?.('fieldset, [role="group"]');
      if (hit) return hit;
      cur = cur.getRootNode?.()?.host ?? null;
    }
    return null;
  };
  const isSecretGroup = (node) => {
    if (!node?.matches?.('fieldset, [role="group"]')) return false;
    const nameStr = [node.getAttribute?.('aria-label') ?? '', node.getAttribute?.('title') ?? '', ...refAttrText(node, 'aria-labelledby'), node.querySelector?.('legend')?.textContent ?? ''].join(' ');
    if (matchesSecret(nameStr)) return true;
    const normName = norm(nameStr);
    if (ORDINARY_NAME_RE.test(normName) && !CODE_HINT_RE.test(normName)) return false;
    return matchesSecret([node.getAttribute?.('aria-description') ?? '', ...refAttrText(node, 'aria-describedby')].join(' '));
  };
  const isOtpAutocomplete = (el) => String(el?.getAttribute?.('autocomplete') ?? '').toLowerCase().split(/\s+/).includes('one-time-code');
  const isOtpBox = (el, peerHasOtp) => {
    if (!el || String(el.tagName ?? '').toUpperCase() !== 'INPUT') return false;
    const type = String(el.getAttribute?.('type') ?? '').toLowerCase();
    if (NON_TEXT.test(type) || ORDINARY_TYPES.has(type)) return false;
    const mlAttr = el.getAttribute?.('maxlength');
    const ml = mlAttr != null && mlAttr !== '' ? Number(mlAttr) : NaN;
    if (Number.isFinite(ml) && ml > 1) return false;
    if (ml === 1) return true;
    const val = String(el.value ?? '');
    if (val.length > 1) return false;
    if (peerHasOtp || isOtpAutocomplete(el)) return true;
    const lbl = norm(`${el.getAttribute?.('aria-label') ?? ''} ${el.getAttribute?.('name') ?? ''} ${el.getAttribute?.('id') ?? ''} ${el.getAttribute?.('placeholder') ?? ''}`);
    if (/\b(?:digit|character|char|box|otp|code|pin)\s*\d+\b/i.test(lbl)) return true;
    const im = String(el.getAttribute?.('inputmode') ?? '').toLowerCase();
    const pat = String(el.getAttribute?.('pattern') ?? '').trim();
    if ((im === 'numeric' || im === 'decimal' || im === 'tel' || (pat && DIGIT_PAT_RE.test(pat))) && (!NON_OTP_NUM_RE.test(lbl) || CODE_HINT_RE.test(lbl))) return true;
    return false;
  };
  const hasSepBetween = (a, b) => {
    if (!a || !b || a === b || a.parentElement !== b.parentElement) return false;
    for (let cur = a.nextElementSibling; cur && cur !== b; cur = cur.nextElementSibling) {
      if (SEP_BLOCK_RE.test(String(cur.tagName ?? '').toUpperCase()) || isSecretGroup(cur)) return true;
    }
    return false;
  };
  const findOtpRun = (el) => {
    if (!el || String(el.tagName ?? '').toUpperCase() !== 'INPUT') return null;
    const type = String(el.getAttribute?.('type') ?? '').toLowerCase();
    if (NON_TEXT.test(type) || ORDINARY_TYPES.has(type)) return null;
    const p1 = el.parentElement;
    if (!p1) return null;
    const visCache = new Map();
    const visCount = (node) => {
      let c = visCache.get(node);
      if (c === undefined) {
        c = Array.from(node.querySelectorAll?.('input') ?? []).filter((i) => !NON_TEXT.test(String(i.getAttribute?.('type') ?? '').toLowerCase())).length;
        visCache.set(node, c);
      }
      return c;
    };
    const wrapped = visCount(p1) <= 3 && !isSecretGroup(p1) && p1.parentElement;
    const scope = wrapped ? p1.parentElement : p1;
    const allInputs = Array.from(scope.querySelectorAll?.('input') ?? []);
    const peerHasOtp = allInputs.some(isOtpAutocomplete);
    let run = [];
    const checkRun = () => {
      if (run.length >= 4 && run.length <= 10 && run.includes(el)) return { scope, peers: run };
      return null;
    };
    for (const peer of allInputs) {
      const pt = String(peer.getAttribute?.('type') ?? '').toLowerCase();
      if (pt === 'hidden') continue;
      if (wrapped) {
        if (peer.parentElement?.parentElement !== scope || visCount(peer.parentElement) > 3 || isSecretGroup(peer.parentElement)) { const hit = checkRun(); if (hit) return hit; run = []; continue; }
      } else if (peer.parentElement !== scope) {
        const hit = checkRun(); if (hit) return hit; run = []; continue;
      }
      if (!isOtpBox(peer, peerHasOtp)) { const hit = checkRun(); if (hit) return hit; run = []; continue; }
      const prev = run[run.length - 1];
      if (prev && hasSepBetween(wrapped ? prev.parentElement : prev, wrapped ? peer.parentElement : peer)) {
        const hit = checkRun(); if (hit) return hit; run = [];
      }
      run.push(peer);
    }
    return checkRun();
  };
  const isSecret = (el, otpRun = undefined) => {
    if (!el || el.nodeType !== 1) return false;
    const tag = String(el.tagName ?? '').toUpperCase();
    const editable = el.isContentEditable === true;
    if (tag !== 'INPUT' && tag !== 'TEXTAREA' && !editable) return false;
    const type = String(el.getAttribute?.('type') ?? '').toLowerCase();
    if (tag === 'INPUT' && NON_TEXT.test(type)) return false;
    if (el.hasAttribute?.('data-impeccable-secret-field') || el.hasAttribute?.('data-impeccable-secret-maybe')) return true;
    if (tag === 'INPUT' && type === 'password') return true;
    const ac = String(el.getAttribute?.('autocomplete') ?? '').toLowerCase().split(/\s+/);
    if (ac.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return true;
    if (['name', 'id', 'placeholder', 'aria-label'].some((a) => /passw|pwd/i.test(el.getAttribute?.(a) ?? ''))) return true;
    const nameParts = ['name', 'id', 'placeholder', 'aria-label', 'title'].map((a) => el.getAttribute?.(a) ?? '').concat(refAttrText(el, 'aria-labelledby'));
    for (const l of Array.from(el.labels ?? [])) nameParts.push(l.textContent ?? '');
    const descParts = [el.getAttribute?.('aria-description') ?? ''].concat(refAttrText(el, 'aria-describedby'));
    const grp = closestGroup(el);
    if (grp) {
      nameParts.push(grp.getAttribute?.('aria-label') ?? '', grp.getAttribute?.('title') ?? '', ...refAttrText(grp, 'aria-labelledby'));
      const legend = grp.querySelector?.('legend')?.textContent;
      if (legend) nameParts.push(legend);
      descParts.push(grp.getAttribute?.('aria-description') ?? '', ...refAttrText(grp, 'aria-describedby'));
    }
    const nameStr = nameParts.join(' ');
    if (matchesSecret(nameStr)) return true;
    const normName = norm(nameStr);
    const ordinary = ORDINARY_TYPES.has(type) || (ORDINARY_NAME_RE.test(normName) && !CODE_HINT_RE.test(normName));
    if (!ordinary && matchesSecret(descParts.join(' '))) return true;
    return Boolean(otpRun !== undefined ? otpRun : findOtpRun(el));
  };
  let nextId = 1;
  const ids = new WeakMap();
  const idOf = (node, prefix) => {
    let id = ids.get(node);
    if (!id) { id = `${prefix}${nextId++}`; ids.set(node, id); }
    return id;
  };
  const emit = (id, val, settled) => {
    const v = String(val ?? '').replace(/\s+/g, ' ').trim();
    if (settled || v.length >= 3 || v === '') {
      globalThis[secretBinding]?.(JSON.stringify({ id, value: v.length > 2048 ? v.slice(0, 2049) : v, settled }));
    }
  };
  const inspectTarget = (el, settled) => {
    const otpRun = findOtpRun(el);
    if (!isSecret(el, otpRun)) return;
    const raw = el.isContentEditable ? el.textContent : el.value;
    emit(idOf(el, 'f'), raw, settled);
    if (otpRun) {
      const parts = [];
      for (const peer of otpRun.peers) {
        const pv = String(peer.value ?? '').replace(/\s+/g, ' ').trim();
        if (pv.length >= 1 && pv.length <= 4) parts.push(pv);
      }
      if (parts.length >= 2 || settled) emit(idOf(otpRun.peers[0], 'g'), parts.length >= 2 ? parts.join('') : '', settled);
      return;
    }
    const scope = closestGroup(el) ?? el.closest?.('form') ?? el.parentElement;
    if (scope?.querySelectorAll) {
      const parts = [];
      for (const peer of Array.from(scope.querySelectorAll('input, textarea'))) {
        if (!isSecret(peer, null)) continue;
        const pv = String(peer.value ?? '').replace(/\s+/g, ' ').trim();
        if (pv.length >= 1 && pv.length <= 4) parts.push(pv);
      }
      if (parts.length >= 2 || settled) emit(idOf(scope, 'g'), parts.length >= 2 ? parts.join('') : '', settled);
    }
  };
  const resolveTarget = (event) => {
    const raw = event.composedPath?.()[0] ?? event.target;
    if (!raw || raw.nodeType !== 1) return raw;
    return raw.isContentEditable && !['INPUT', 'TEXTAREA'].includes(String(raw.tagName ?? '').toUpperCase())
      ? (raw.closest?.('[contenteditable="true"], [contenteditable=""]') ?? raw)
      : raw;
  };
  addEventListener('input', (event) => {
    if (!event.isTrusted) return;
    inspectTarget(resolveTarget(event), false);
  }, { capture: true, passive: true });
  for (const type of ['change', 'focusout']) addEventListener(type, (event) => {
    if (!event.isTrusted) return;
    inspectTarget(resolveTarget(event), true);
  }, { capture: true, passive: true });
  addEventListener('paste', (event) => {
    if (!event.isTrusted) return;
    const target = resolveTarget(event);
    if (!isSecret(target)) return;
    emit(idOf(target, 'p'), event.clipboardData?.getData?.('text'), true);
  }, { capture: true, passive: true });
  addEventListener('submit', (event) => {
    if (!event.isTrusted) return;
    const form = event.composedPath?.()[0] ?? event.target;
    if (!form?.querySelectorAll) return;
    for (const field of Array.from(form.querySelectorAll('input, textarea, [contenteditable="true"], [contenteditable=""]'))) {
      inspectTarget(field, true);
    }
  }, { capture: true, passive: true });
}
hooks.opened.push(async (tab, again = false) => {
  const source = `(${feelInput})(${JSON.stringify(FELT)}, ${JSON.stringify(SECRET_SEEN)})`;
  await cmd('Runtime.enable');
  await cmd('Runtime.addBinding', { name: FELT, executionContextName: LOOKOUT });
  await cmd('Runtime.addBinding', { name: SECRET_SEEN, executionContextName: LOOKOUT });
  await cmd('Page.addScriptToEvaluateOnNewDocument', { source, worldName: LOOKOUT });
  // A document already there (the person's own tab, or the debugger back on it) and its already-loaded child frames are felt from now on.
  if (tab.adopted || again) {
    await inLookout(source);
    const tree = (await cmd('Page.getFrameTree').catch(() => null))?.frameTree;
    const visit = async (node) => {
      for (const child of node?.childFrames ?? []) {
        const fid = child.frame?.id;
        if (fid && !sessionOfFrame(fid)) {
          const world = await cmd('Page.createIsolatedWorld', { frameId: fid, worldName: LOOKOUT }).catch(() => null);
          if (world?.executionContextId) {
            await cmd('Runtime.evaluate', { expression: source, contextId: world.executionContextId, returnByValue: true }).catch(() => null);
          }
        }
        await visit(child);
      }
    };
    await visit(tree);
  }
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
/** Whether the film takes nothing now: paused, the person's, over (`emptied`), after a sign-in until sealed, or after secret-store overflow. */
const blind = (tab) => hush || theirs || Boolean(tab.emptying) || Boolean(tab.withdrawn && tab.secret) || Boolean(tab.secretStoreFull);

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
  // Clear in-flight request records on any seal so requests started before or during sign-in/takeover never surface after resume.
  tab.requests?.clear();
  // Drop any console/network logs recorded on a sign-in page before spotted() sealed it.
  if (tab.secret && tab.agent && tab.url) {
    tab.consoleErrors = tab.consoleErrors.filter((entry) => entry.page !== tab.url);
    tab.networkFailures = tab.networkFailures.filter((entry) => entry.page !== tab.url);
  }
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
/** That world on the page itself, made once a document. */
async function readerWorld(tab) {
  if (tab.reader?.loader === tab.loader) return tab.reader.context;
  const { loader } = tab;
  const { executionContextId } = await cmd('Page.createIsolatedWorld', { frameId: tab.mainFrame, worldName: READER });
  tab.reader = { loader, context: executionContextId };
  return executionContextId;
}
/**
 * `run` in that world. Its world gone with its document before the script started: made again, once. Never a script the
 * page left mid-way ("Execution context was destroyed"): the server reads that as the page having moved on.
 */
async function inReader(tab, run) {
  try {
    return await run(await readerWorld(tab));
  } catch (err) {
    if (!tab.reader || !/Cannot find context/i.test(err.message)) throw err;
    tab.reader = null;
    return run(await readerWorld(tab));
  }
}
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
      if (!exceptionDetails && result?.value) return await lookOnStage(result.value);
    } catch { /* its world went with its document */ }
    tab.lookout = null;
  }
  return null;
}

/**
 * What `look` sees with the stage's own page counted in: a password there pauses the walk as one on the page does, and
 * focus in it is judged by the field it is in. Null when the stage can't be read, as for a page between documents, unless
 * the page itself shows a sign-in: that still counts.
 */
async function lookOnStage(seen) {
  const stage = await stageNow();
  if (!stage) return seen;
  const inside = await onStage(stage, `(${lookInPage})()`);
  if (!inside?.value) return signInShows(walk, seen) ? seen : null;
  const own = inside.value;
  const focus = seen.focus === 'frame' && (await focusOnStage(stage)) ? own.focus : seen.focus;
  return { ...seen, password: seen.password || own.password, filled: seen.filled || own.filled, maybe: seen.maybe || own.maybe, focus };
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
  if (!on) {
    await chrome.scripting.executeScript({ target, injectImmediately: true, func: coverEchoes, args: [false, COVER_MS, []] }).catch(() => []);
    return true;
  }
  if (!frames || walk?.secretStoreFull) return false;
  let echoRan = await chrome.scripting.executeScript({ target, injectImmediately: true, func: coverEchoes, args: [true, COVER_MS, allWalkSecrets(walk)] }).catch(() => []);
  let learnedAny = false;
  for (const r of echoRan) {
    if (r?.result?.overflow) { markSecretStoreFull(walk); return false; }
    for (const v of r?.result?.learned ?? []) if (learnWalkSecret(v)) learnedAny = true;
  }
  if (walk?.secretStoreFull) return false;
  if (learnedAny && frames.length > 1) {
    echoRan = await chrome.scripting.executeScript({ target, injectImmediately: true, func: coverEchoes, args: [true, COVER_MS, allWalkSecrets(walk)] }).catch(() => []);
    for (const r of echoRan) if (r?.result?.overflow) { markSecretStoreFull(walk); return false; }
  }
  const echoOk = new Set(echoRan.filter((r) => r?.result && typeof r.result.bare === 'number' && r.result.bare === 0).map((r) => r.frameId));
  // Then checked as drawn, in a run of its own right before the picture (`coverHolds` + live-DOM `coverEchoes('check')`):
  // a frame whose page stripped a cover or swapped in a fresh replacement element counts as not covered.
  const held = await chrome.scripting.executeScript({ target, injectImmediately: true, func: helpers.coverHolds }).catch(() => []);
  const echoHeld = await chrome.scripting.executeScript({ target, injectImmediately: true, func: coverEchoes, args: ['check', 0, allWalkSecrets(walk)] }).catch(() => []);
  const holds = new Set(held.filter((r) => r.result === 0).map((r) => r.frameId));
  const echoHolds = new Set(echoHeld.filter((r) => r?.result && typeof r.result.bare === 'number' && r.result.bare === 0 && !r.result.overflow).map((r) => r.frameId));
  const done = new Set(ran.filter((r) => typeof r.result === 'number' && holds.has(r.frameId) && echoOk.has(r.frameId) && echoHolds.has(r.frameId)).map((r) => r.frameId));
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

/**
 * Run by the extension in each frame: covers non-field elements whose rendered text, input value, alt text, or CSS
 * pseudo-element content echoes any remembered walk secret or any confirmed secret field currently on the page
 * (whole or split across elements, in any letter case, and numbers however they are spaced). Self-contained
 * so `chrome.scripting.executeScript` can serialize it into every frame and pierce open/closed shadow roots.
 */
export function coverEchoes(on, forMs, needles) {
  const g = globalThis;
  const mark = '--secret-echo-cover';
  const attr = 'data-impeccable-echo-cover';
  const htmlNs = 'http://www.w3.org/1999/xhtml';
  const svgNs = 'http://www.w3.org/2000/svg';
  const wear = { filter: 'brightness(0)', 'background-color': '#000', 'box-shadow': 'inset 0 0 0 100vmax #000', color: 'transparent', '-webkit-text-fill-color': 'transparent', 'text-shadow': 'none', 'caret-color': 'transparent', transition: 'none' };
  const svgWear = { opacity: '0', visibility: 'hidden', transition: 'none' };
  const rule = `@layer secret-echo-cover { [${attr}] { ${mark}: 1; filter: brightness(0) !important; background-color: #000 !important; box-shadow: inset 0 0 0 100vmax #000 !important; color: transparent !important; -webkit-text-fill-color: transparent !important; text-shadow: none !important; caret-color: transparent !important; } }`;
  const keptSym = Symbol.for('secret-echo-kept');
  const keptOf = (el) => {
    const view = el?.ownerDocument?.defaultView ?? g;
    return (view[keptSym] ??= new Map());
  };
  const timer = Symbol.for('secret-echo-timer');
  const ours = (sheet) => { try { return sheet.cssRules[0]?.cssText.includes(mark) === true; } catch { return false; } };
  const shadow = (el) => {
    if (el.shadowRoot || (el.namespaceURI && el.namespaceURI !== htmlNs)) return el.shadowRoot ?? null;
    try { return g.chrome?.dom?.openOrClosedShadowRoot?.(el) ?? null; } catch { return null; }
  };
  const walkRoots = (root, fn) => {
    fn(root);
    for (const el of Array.from(root.querySelectorAll('*'))) {
      const own = shadow(el);
      if (own) walkRoots(own, fn);
      if (el.tagName !== 'IFRAME' && el.tagName !== 'FRAME') continue;
      let inner = null;
      try { inner = el.contentDocument ?? null; } catch { inner = null; }
      if (inner?.defaultView) walkRoots(inner, fn);
    }
  };
  const restoreEl = (el, saved) => {
    if (!saved) return;
    for (const [prop, [val, pri]] of Object.entries(saved.props)) {
      if (val) el.style?.setProperty(prop, val, pri);
      else el.style?.removeProperty(prop);
    }
    if (!saved.styled && el.getAttribute?.('style') === '') el.removeAttribute?.('style');
    el.removeAttribute?.(attr);
  };
  const viewsSeen = new Set([g]);
  const off = () => {
    walkRoots(g.document, (root) => {
      const view = root.defaultView ?? root.ownerDocument?.defaultView;
      if (view) viewsSeen.add(view);
      const others = root.adoptedStyleSheets?.filter((sheet) => !ours(sheet));
      if (others && others.length !== root.adoptedStyleSheets.length) root.adoptedStyleSheets = others;
    });
    for (const view of viewsSeen) {
      const map = view[keptSym];
      if (!map) continue;
      for (const [el, saved] of map) restoreEl(el, saved);
      map.clear();
    }
  };
  const checkOnly = on === 'check';
  if (!on) {
    off();
    g.clearTimeout(g[timer]);
    return { covered: 0, bare: 0, learned: [] };
  }

  const MASK_RE = /^[\u2022\u25cf\u25cb*\s]+$/;
  const NON_TEXT = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i;
  const ORDINARY_TYPES = new Set(['email', 'url', 'search']);
  const ORDINARY_NAME_RE = /\b(?:email|e\s*mail|username|user\s*name|phone|mobile|telephone|search|address|street|city|zip|postal|first\s*name|last\s*name|full\s*name|company|website|url)\b/;
  const NON_OTP_NUM_RE = /\b(?:zip|postal|year|month|day|qty|quantity|amount|price|age|count|width|height|port|phone|mobile|email|address|street)\b/;
  const CODE_HINT_RE = /\b(?:code|otp|pin|token|key|secret|pass|cvv|cvc|csc|2fa|mfa|totp|verify|verification|digit|auth)\b/;
  const DIGIT_PAT_RE = /^\^?(?:\\d|\[0-9\]|\[0-9a-zA-Z\]|\.)(?:\{1\}|\*|\+)?\$?$/;
  const SEP_BLOCK_RE = /^(?:H[1-6]|LEGEND|HR|FIELDSET)$/;
  const COVER_SECRETS_SEL = 'input[type="password" i], [data-impeccable-secret-field], [data-impeccable-secret-maybe], input:not([type="checkbox" i], [type="radio" i], [type="button" i], [type="submit" i], [type="hidden" i], [type="file" i], [type="range" i], [type="color" i], [type="image" i], [type="reset" i], [type="date" i], [type="datetime-local" i], [type="month" i], [type="time" i], [type="week" i]):is([name*="passw" i], [name*="pwd" i], [id*="passw" i], [id*="pwd" i], [placeholder*="passw" i], [placeholder*="pwd" i], [aria-label*="passw" i], [aria-label*="pwd" i]), [autocomplete*="password" i], [autocomplete*="one-time-code" i], [autocomplete*="cc-" i]';
  const SECRET_RE = /\b(?:pass\s*word|pass\s*phrase|pass\s*code|passwd|pwd|card\s*(?:number|num|no)|cc\s*(?:num(?:ber)?|no|code|exp(?:ir(?:y|ation))?|cvv|cvc|csc)|credit\s*card|debit\s*card|payment\s*card|card\s*expir(?:y|ation)|expir(?:y|ation)\s*(?:date|month|year)|card\s*security|security\s*code|cvv2?|cvc2?|csc|cardholder|one\s*time\s*(?:code|pass(?:word|code)?)|otp|2fa|mfa|totp|verification\s*code|auth(?:entication|orization)?\s*code|login\s*code|sign\s*in\s*code|confirmation\s*code|recovery\s*code|backup\s*code|(?:email|phone|mobile|sms|text)\s*code|pin\s*(?:code|number)|security\s*pin|enter\s*(?:your\s*)?pin|api\s*key|secret\s*key|access\s*token|auth\s*token|bearer\s*token|private\s*key|client\s*secret|webhook\s*secret|signing\s*secret|recovery\s*key|seed\s*phrase|social\s*security|ssn|tax\s*id|routing\s*number|bank\s*account(?:\s*number)?|iban)\b|passw/;
  const SECRET_EXACT_SET = new Set(['pin', 'cc', 'ccv', 'cid', 'cvn', 'pan', 'cvv', 'cvc', 'otp', 'ssn', 'iban']);
  const normSecret = (s) => String(s ?? '').normalize('NFKC').replace(/([a-z])([A-Z])/g, '$1 $2').replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  const isSecretName = (s) => { const n = normSecret(s); return Boolean(n) && (SECRET_EXACT_SET.has(n) || SECRET_RE.test(n)); };
  const refCache = new Map();
  const nodeTexts = (node) => {
    let cached = refCache.get(node);
    if (cached) return cached;
    const readIds = (attrName) => {
      const out = [];
      const root = node.getRootNode?.();
      for (const id of String(node.getAttribute?.(attrName) ?? '').trim().split(/\s+/)) {
        if (id) out.push(root?.getElementById?.(id)?.textContent ?? node.ownerDocument?.getElementById?.(id)?.textContent ?? '');
      }
      return out;
    };
    cached = {
      name: [node.getAttribute?.('aria-label') ?? '', node.getAttribute?.('title') ?? '', ...readIds('aria-labelledby')].join(' '),
      desc: [node.getAttribute?.('aria-description') ?? '', ...readIds('aria-describedby')].join(' '),
    };
    refCache.set(node, cached);
    return cached;
  };
  const closestGroup = (el) => {
    for (let cur = el; cur;) {
      const hit = cur.closest?.('fieldset, [role="group"]');
      if (hit) return hit;
      cur = cur.getRootNode?.()?.host ?? null;
    }
    return null;
  };
  const isSecretGroup = (node) => {
    if (!node?.matches?.('fieldset, [role="group"]')) return false;
    const gt = nodeTexts(node);
    const nameStr = `${gt.name} ${node.querySelector?.('legend')?.textContent ?? ''}`;
    if (isSecretName(nameStr)) return true;
    const normName = normSecret(nameStr);
    if (ORDINARY_NAME_RE.test(normName) && !CODE_HINT_RE.test(normName)) return false;
    return isSecretName(gt.desc);
  };
  const isOtpAutocomplete = (el) => String(el?.getAttribute?.('autocomplete') ?? '').toLowerCase().split(/\s+/).includes('one-time-code');
  const isOtpBox = (el, peerHasOtp) => {
    if (String(el.tagName ?? '').toUpperCase() !== 'INPUT') return false;
    const type = String(el.getAttribute?.('type') ?? '').toLowerCase();
    if (NON_TEXT.test(type) || ORDINARY_TYPES.has(type)) return false;
    const mlAttr = el.getAttribute?.('maxlength');
    const ml = mlAttr != null && mlAttr !== '' ? Number(mlAttr) : NaN;
    if (Number.isFinite(ml) && ml > 1) return false;
    if (ml === 1) return true;
    const val = String(el.value ?? '');
    if (val.length > 1) return false;
    if (peerHasOtp || isOtpAutocomplete(el)) return true;
    const lbl = normSecret(`${el.getAttribute?.('aria-label') ?? ''} ${el.getAttribute?.('name') ?? ''} ${el.getAttribute?.('id') ?? ''} ${el.getAttribute?.('placeholder') ?? ''}`);
    if (/\b(?:digit|character|char|box|otp|code|pin)\s*\d+\b/i.test(lbl)) return true;
    const im = String(el.getAttribute?.('inputmode') ?? '').toLowerCase();
    const pat = String(el.getAttribute?.('pattern') ?? '').trim();
    if ((im === 'numeric' || im === 'decimal' || im === 'tel' || (pat && DIGIT_PAT_RE.test(pat))) && (!NON_OTP_NUM_RE.test(lbl) || CODE_HINT_RE.test(lbl))) return true;
    return false;
  };
  const hasSepBetween = (a, b) => {
    if (!a || !b || a === b || a.parentElement !== b.parentElement) return false;
    for (let cur = a.nextElementSibling; cur && cur !== b; cur = cur.nextElementSibling) {
      if (SEP_BLOCK_RE.test(String(cur.tagName ?? '').toUpperCase()) || isSecretGroup(cur)) return true;
    }
    return false;
  };
  const otpRunInputs = new Set();
  const otpRunScope = new Map();
  const collectOtpRuns = (root) => {
    const inputs = Array.from(root.querySelectorAll('input'));
    const visByParent = new Map();
    const otpByScope = new Set();
    for (const el of inputs) {
      const t = String(el.getAttribute?.('type') ?? '').toLowerCase();
      if (isOtpAutocomplete(el)) {
        if (el.parentElement) otpByScope.add(el.parentElement);
        if (el.parentElement?.parentElement) otpByScope.add(el.parentElement.parentElement);
      }
      if (!NON_TEXT.test(t) && el.parentElement) visByParent.set(el.parentElement, (visByParent.get(el.parentElement) ?? 0) + 1);
    }
    let run = [];
    let runScope = null;
    let runWrapped = false;
    const flush = () => {
      if (run.length >= 4 && run.length <= 10) {
        const key = run[0];
        for (const el of run) { otpRunInputs.add(el); otpRunScope.set(el, key); }
      }
      run = [];
      runScope = null;
      runWrapped = false;
    };
    for (const el of inputs) {
      const t = String(el.getAttribute?.('type') ?? '').toLowerCase();
      if (t === 'hidden') continue;
      const p1 = el.parentElement;
      const wrapped = Boolean(p1 && visByParent.get(p1) <= 3 && !isSecretGroup(p1) && p1.parentElement);
      const scope = wrapped ? p1.parentElement : p1;
      const peerHasOtp = Boolean((scope && otpByScope.has(scope)) || (p1 && otpByScope.has(p1)));
      if (!isOtpBox(el, peerHasOtp)) { flush(); continue; }
      const prev = run[run.length - 1];
      if (prev) {
        const same = scope === runScope && wrapped === runWrapped && !hasSepBetween(wrapped ? prev.parentElement : prev, wrapped ? p1 : el);
        if (!same) flush();
      }
      if (!run.length) { runScope = scope; runWrapped = wrapped; }
      run.push(el);
    }
    flush();
  };
  const isConfirmedSecretInput = (el) => {
    const tag = String(el.tagName ?? '').toUpperCase();
    const editable = el.isContentEditable === true;
    if (tag !== 'INPUT' && tag !== 'TEXTAREA' && !editable) return false;
    const type = String(el.getAttribute?.('type') ?? '').toLowerCase();
    if (tag === 'INPUT' && NON_TEXT.test(type)) return false;
    if (el.hasAttribute?.('data-impeccable-secret-field') || el.hasAttribute?.('data-impeccable-secret-maybe')) return true;
    if (tag === 'INPUT' && type === 'password') return true;
    const ac = String(el.getAttribute?.('autocomplete') ?? '').toLowerCase().split(/\s+/);
    if (ac.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return true;
    if (['name', 'id', 'placeholder', 'aria-label'].some((a) => /passw|pwd/i.test(el.getAttribute?.(a) ?? ''))) return true;
    if (otpRunInputs.has(el)) return true;
    const own = nodeTexts(el);
    const nameParts = ['name', 'id', 'placeholder'].map((a) => el.getAttribute?.(a) ?? '');
    nameParts.push(own.name);
    for (const l of Array.from(el.labels ?? [])) nameParts.push(l.textContent ?? '');
    const descParts = [own.desc];
    const grp = closestGroup(el);
    if (grp) {
      const gt = nodeTexts(grp);
      nameParts.push(gt.name);
      const legend = grp.querySelector?.('legend')?.textContent;
      if (legend) nameParts.push(legend);
      descParts.push(gt.desc);
    }
    const nameStr = nameParts.join(' ');
    if (isSecretName(nameStr)) return true;
    const normName = normSecret(nameStr);
    const ordinary = ORDINARY_TYPES.has(type) || (ORDINARY_NAME_RE.test(normName) && !CODE_HINT_RE.test(normName));
    return !ordinary && isSecretName(descParts.join(' '));
  };

  const given = new Set((Array.isArray(needles) ? needles : []).map((v) => String(v ?? '').replace(/\s+/g, ' ').trim()).filter((v) => v.length >= 3 && !MASK_RE.test(v)));
  const vals = new Set(given);
  const learned = [];
  let overflow = false;
  const addVal = (raw) => {
    const v = String(raw ?? '').replace(/\s+/g, ' ').trim();
    if (v.length < 3 || MASK_RE.test(v) || vals.has(v)) return;
    if (vals.size >= 64) { overflow = true; return; }
    vals.add(v);
    if (!given.has(v)) learned.push(v);
  };
  const secretInputs = new Set();
  walkRoots(g.document, (root) => {
    collectOtpRuns(root);
    const shortRun = [];
    const flushShort = () => {
      if (shortRun.length >= 2) {
        const byGroup = new Map();
        for (const item of shortRun) {
          const list = byGroup.get(item.group) ?? [];
          list.push(item.v);
          byGroup.set(item.group, list);
        }
        for (const parts of byGroup.values()) {
          if (parts.length >= 2) {
            const joined = parts.join('');
            const minJoined = parts.every((p) => p.length === 1) ? 3 : 4;
            if (joined.length >= minJoined && joined.length <= 64) addVal(joined);
          }
        }
      }
      shortRun.length = 0;
    };
    for (const el of Array.from(root.querySelectorAll('input, textarea, [contenteditable]:not([contenteditable="false" i])'))) {
      if (String(el.tagName ?? '').toUpperCase() === 'INPUT' && String(el.getAttribute?.('type') ?? '').toLowerCase() === 'hidden') continue;
      if (!isConfirmedSecretInput(el)) { flushShort(); continue; }
      secretInputs.add(el);
      const rawVal = el.isContentEditable ? el.textContent : el.value;
      const v = String(rawVal ?? '').replace(/\s+/g, ' ').trim();
      if (!v || MASK_RE.test(v)) { flushShort(); continue; }
      if (v.length >= 3) addVal(v);
      if (v.length <= 4) {
        const group = otpRunScope.get(el) ?? closestGroup(el) ?? el.closest?.('form') ?? el.parentElement ?? root;
        shortRun.push({ v, group });
      } else flushShort();
    }
    flushShort();
  });

  if (overflow) {
    if (!checkOnly) { off(); g.clearTimeout(g[timer]); }
    return { covered: 0, bare: 0, learned: checkOnly ? [] : learned, overflow: true };
  }
  if (!vals.size && !secretInputs.size) {
    if (!checkOnly) { off(); g.clearTimeout(g[timer]); }
    return { covered: 0, bare: 0, learned: [] };
  }

  // The same rules as `compileSecretMatcher` in redact.js, repeated because this function runs inside the page.
  // Text without its spaces (for a number, its hyphens too) and in one letter case, with where each character stood.
  // Lower, upper, lower: letters whose other case is longer (\u00df and SS, \u0130) come out the same either way.
  const squeeze = (text, drop) => {
    const from = [], to = [], gaps = [];
    let out = '', i = 0, gap = 0;
    for (const c of text) {
      if (drop.test(c)) gap += 1;
      else {
        const same = c.toLowerCase().toUpperCase().toLowerCase();
        out += same;
        for (let k = 0; k < same.length; k++) { from.push(i); to.push(i + c.length); gaps.push(gap); }
      }
      i += c.length;
    }
    return { out, from, to, gaps };
  };
  const SPACE = /\s/, SPACE_OR_HYPHEN = /[\s-]/;
  const known = [...vals].map((v) => {
    const digits = v.replace(/[\s-]/g, '');
    const number = digits.length >= 3 && digits.length <= 32 && /^\d+$/.test(digits);
    const find = number ? digits : squeeze(v, SPACE).out;
    return { find, number, short: find.length <= 3, tiny: find.length < 3, spaced: SPACE.test(v), letter: number ? /\d/ : /[\p{L}\p{N}]/u };
  });
  const matchSpans = (text) => {
    const inWord = (i, letter) => i > 0 && i < text.length && letter.test(text[i - 1]) && letter.test(text[i]);
    const words = squeeze(text, SPACE), numbers = known.some((k) => k.number) ? squeeze(text, SPACE_OR_HYPHEN) : words;
    const spans = [];
    for (const { find, number, short, tiny, spaced, letter } of known) {
      const { out, from, to, gaps } = number ? numbers : words;
      for (let k = out.indexOf(find); k >= 0; k = out.indexOf(find, k + 1)) {
        const last = k + find.length - 1, start = from[k], end = to[last];
        // Three characters turn up inside ordinary words and longer numbers, and so do letters read across a space
        // ("cat sat" holds "cats"), so these must stand alone.
        const alone = short || (!number && !spaced && gaps[k] !== gaps[last]);
        // "s k" is not "sk": with under three letters, the space is part of what was typed.
        if (tiny && gaps[k] === gaps[last]) continue;
        if (!alone || (!inWord(start, letter) && !inWord(end, letter))) spans.push([start, end]);
      }
    }
    return spans;
  };

  const SKIP_TAGS = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'HEAD', 'TITLE', 'META', 'LINK', 'OPTION', 'OPTGROUP']);
  const BLOCK_TAGS = new Set(['P', 'LI', 'TR', 'TABLE', 'UL', 'OL', 'DL', 'DT', 'DD', 'BLOCKQUOTE', 'ARTICLE', 'SECTION', 'MAIN', 'HEADER', 'FOOTER', 'NAV', 'ASIDE', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'DIALOG', 'FORM', 'FIELDSET', 'HR', 'CAPTION', 'FIGCAPTION']);
  const isDrawnCovered = (el) => {
    try {
      const look = el.ownerDocument?.defaultView?.getComputedStyle(el);
      const drawn = Boolean(look?.display) && look.display !== 'none' && (el.getClientRects?.().length ?? 1) > 0;
      if (!drawn) return true;
      if (el.namespaceURI === svgNs) return look.visibility === 'hidden' || look.opacity === '0';
      const black = look.backgroundColor === 'rgb(0, 0, 0)' || /^rgb\(0, 0, 0\) .*inset/.test(look.boxShadow ?? '');
      return /brightness\(0\)/.test(look.filter ?? '') && black && /^(?:transparent|rgba\(0, 0, 0, 0\))$/.test(look.webkitTextFillColor ?? 'transparent');
    } catch {
      return false;
    }
  };
  const coverKept = g[Symbol.for('secret-cover-kept')];
  const hits = new Set();
  let bare = 0;
  for (const el of secretInputs) {
    // Fields matching coverSecrets' selector (across both LOOKOUT and scripting worlds) are owned by coverSecrets so
    // coverEchoes never snapshots their black inline styles; if one isn't drawn black, count it bare directly.
    const ownedByCoverSecrets = Boolean(coverKept?.has?.(el) || el.matches?.(COVER_SECRETS_SEL));
    if (ownedByCoverSecrets) {
      if (!isDrawnCovered(el)) bare += 1;
    } else {
      hits.add(el);
    }
  }
  const sheetDone = new Set();
  const ensureSheet = (root, Made) => {
    if (!root?.adoptedStyleSheets || !Made || sheetDone.has(root)) return;
    sheetDone.add(root);
    const others = root.adoptedStyleSheets.filter((sheet) => !ours(sheet));
    if (others.length === root.adoptedStyleSheets.length) {
      const sheet = new Made();
      sheet.replaceSync(rule);
      root.adoptedStyleSheets = [...others, sheet];
    }
  };
  const scanRoot = (root, Made) => {
    const run = [];
    const flush = () => {
      if (!run.length) return;
      if (run.length === 1) {
        if (matchSpans(run[0].text).length) hits.add(run[0].el);
      } else {
        const ends = [];
        let joined = '';
        for (const item of run) { joined += item.text; ends.push(joined.length); }
        for (const [s, e] of matchSpans(joined)) {
          const first = ends.findIndex((x) => x > s);
          const last = ends.findIndex((x) => x >= e);
          if (first !== -1 && last >= first) for (let i = first; i <= last; i++) hits.add(run[i].el);
        }
      }
      run.length = 0;
    };
    const walkNode = (node) => {
      if (!node) return;
      if (node.nodeType === 3) {
        const el = node.parentElement;
        if (!el || SKIP_TAGS.has(String(el.tagName ?? '').toUpperCase()) || secretInputs.has(el)) return;
        const txt = String(node.nodeValue ?? '');
        if (txt) run.push({ el, text: txt });
        return;
      }
      if (node.nodeType !== 1 && node.nodeType !== 9 && node.nodeType !== 11) return;
      const tag = node.nodeType === 1 ? String(node.tagName ?? '').toUpperCase() : '';
      if (tag && (SKIP_TAGS.has(tag) || secretInputs.has(node))) { flush(); return; }
      const isBlock = tag && BLOCK_TAGS.has(tag);
      if (isBlock) flush();
      if (node.nodeType === 1) {
        if ((tag === 'INPUT' && String(node.getAttribute?.('type') ?? '').toLowerCase() !== 'hidden') || tag === 'TEXTAREA') {
          if (node.value && matchSpans(String(node.value)).length) hits.add(node);
        }
        if (tag === 'SELECT') {
          const selText = node.options?.[node.selectedIndex]?.text ?? '';
          if (selText && matchSpans(String(selText)).length) hits.add(node);
        }
        if (tag === 'IMG' && node.alt && matchSpans(String(node.alt)).length) hits.add(node);
        const view = node.ownerDocument?.defaultView;
        if (view?.getComputedStyle) {
          for (const pseudo of ['::before', '::after']) {
            try {
              const content = view.getComputedStyle(node, pseudo)?.content;
              if (content && content.length > 2 && content[0] === '"' && content[content.length - 1] === '"' && matchSpans(content.slice(1, -1)).length) hits.add(node);
            } catch { /* ignore */ }
          }
        }
        const own = shadow(node);
        if (own) { flush(); scanRoot(own, Made); }
        if (tag === 'IFRAME' || tag === 'FRAME') {
          flush();
          let inner = null;
          try { inner = node.contentDocument ?? null; } catch { inner = null; }
          if (inner?.defaultView) scanRoot(inner, inner.defaultView.CSSStyleSheet);
          return;
        }
      }
      for (const child of Array.from(node.childNodes ?? [])) walkNode(child);
      if (isBlock) flush();
    };
    walkNode(root === g.document ? (g.document.body ?? g.document.documentElement) : root);
    flush();
    if (!checkOnly && hits.size) ensureSheet(root, Made);
  };
  if (vals.size) scanRoot(g.document, g.CSSStyleSheet);
  if (checkOnly) {
    walkRoots(g.document, (root) => {
      const view = root.defaultView ?? root.ownerDocument?.defaultView;
      if (view) viewsSeen.add(view);
    });
    const toVerify = new Set(hits);
    for (const view of viewsSeen) {
      const map = view[keptSym];
      if (map) for (const el of map.keys()) if (el?.isConnected) toVerify.add(el);
    }
    for (const rawEl of toVerify) {
      let el = rawEl;
      while (el && !el.style) el = el.parentElement;
      if (!el?.style || !isDrawnCovered(el)) bare += 1;
    }
    return { covered: toVerify.size, bare, learned: [], ...(overflow ? { overflow: true } : {}) };
  }
  for (const el of hits) {
    const r = el.getRootNode?.();
    const Made = (r?.defaultView ?? el.ownerDocument?.defaultView ?? g).CSSStyleSheet;
    if (r) ensureSheet(r, Made);
  }

  walkRoots(g.document, (root) => {
    const view = root.defaultView ?? root.ownerDocument?.defaultView;
    if (view) viewsSeen.add(view);
  });
  for (const view of viewsSeen) {
    const map = view[keptSym];
    if (!map) continue;
    for (const [el, saved] of [...map]) {
      if (!hits.has(el)) { restoreEl(el, saved); map.delete(el); }
    }
  }
  for (const rawEl of hits) {
    let el = rawEl;
    while (el && !el.style) el = el.parentElement;
    if (!el?.style) { bare += 1; continue; }
    const isSvg = el.namespaceURI === svgNs;
    const propsToSet = isSvg ? svgWear : wear;
    const map = keptOf(el);
    // Each document owns its own kept map on its defaultView; if another world already marked el, never snapshot black cover styles as originals.
    if (map.has(el) || !el.hasAttribute(attr)) {
      const saved = map.get(el) ?? { styled: el.hasAttribute('style'), props: {} };
      el.setAttribute(attr, '');
      for (const [prop, val] of Object.entries(propsToSet)) {
        if (!(prop in saved.props)) saved.props[prop] = [el.style.getPropertyValue(prop), el.style.getPropertyPriority(prop)];
        el.style.setProperty(prop, val, 'important');
      }
      map.set(el, saved);
    }
    if (!isDrawnCovered(el)) bare += 1;
  }
  g.clearTimeout(g[timer]);
  if (forMs) g[timer] = g.setTimeout(off, forMs);
  return { covered: hits.size, bare, learned, ...(overflow ? { overflow: true } : {}) };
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
 * The words of the row the control under a press sits in, from the node Chrome hit: its table row, list item or
 * article, else the widest box around it that holds no other control like it (same tag, same words). A box that does
 * spans rows, so the row is never read past it; with none below it, which row is meant can't be told: ''. Runs in the
 * walk's own world.
 */
function rowAt(start) {
  const control = 'a, button, [role="button"], [role="link"], [role="menuitem"], [role="option"], input:not([type="hidden"]), select, textarea, summary, label, [onclick]';
  const tag = (e) => String(e?.localName ?? e?.tagName ?? '').toLowerCase();
  const up = (e) => e?.parentElement ?? e?.getRootNode?.()?.host ?? null;
  // Each piece of text apart: innerText runs "Pothos" and a "Delete" button beside it together into one word.
  const text = (e) => {
    if (!e?.childNodes) return String(e?.innerText || e?.textContent || '').replace(/\s+/g, ' ').trim();
    const parts = [];
    const take = (n) => { if (parts.length > 400) return; if (n.nodeType === 3) parts.push(n.nodeValue); else if (!['script', 'style', 'template'].includes(tag(n))) for (const c of n.childNodes) take(c); };
    take(e);
    return parts.join(' ').replace(/\s+/g, ' ').trim();
  };
  const named = (c) => text(c) || c?.getAttribute?.('aria-label') || c?.getAttribute?.('title') || '';
  let own = start && start.nodeType !== 1 ? up(start) : start;
  for (let e = own; e; e = up(e)) if (e.closest?.(control) === e) { own = e; break; }
  const said = text(own);
  const like = [tag(own), named(own)].join('\u0000');
  let widest = '';
  for (let e = up(own), n = 0; e && n < 12 && !['body', 'html'].includes(tag(e)); e = up(e), n++) {
    if ([...(e.querySelectorAll?.(control) ?? [])].some((c) => c !== own && [tag(c), named(c)].join('\u0000') === like)) break;
    const row = text(e);
    if (row.length > 2000) break;
    if (row === said) continue;
    if (['tr', 'li', 'article'].includes(tag(e)) || ['row', 'listitem', 'article'].includes(e.getAttribute?.('role'))) return row;
    widest = row;
  }
  return widest;
}

/**
 * The whole name of the button under a press, from the node Chrome hit: its text, label, title and value, however long.
 * `submitsAt` reads no text past 40 characters, and the server names a button by more. '' for anything but a button: a
 * box that takes clicks can hold many rows, and its words tell none of them. Runs in the walk's own world.
 */
function buttonAt(start) {
  for (let e = start; e; e = e.parentElement ?? e.getRootNode?.()?.host ?? null) {
    if (e.nodeType !== 1) continue;
    const tag = String(e.localName ?? '').toLowerCase();
    const input = tag === 'input' && /^(?:submit|button|image)$/i.test(e.getAttribute('type') ?? '');
    if (input || tag === 'button' || e.getAttribute('role') === 'button') return [e.innerText || e.textContent, e.getAttribute('aria-label'), e.getAttribute('title'), input ? e.value : ''].filter(Boolean).join(' ');
    if (['a', 'input', 'select', 'textarea', 'summary', 'label'].includes(tag) || /^(?:link|menuitem|option|tab|switch|checkbox|radio)/.test(e.getAttribute('role') ?? '') || e.getAttribute('onclick') !== null) return '';
  }
  return '';
}

/**
 * What a free walk asks the person before: the control a click, Enter or Space, or a typed new line would
 * press that sends something, unless the server marked it or has opened writes for a deed its plan approved: its name
 * and its row (`pressedNow`), or null. `around` runs the look (the badge hides for it).
 */
export async function submitIn(name, req, around = (look) => look()) {
  const tab = walk;
  if (!tab?.free || tab.writesOpen) return null;
  const how = pressOf(tab, name, req);
  if (!how) return null;
  const press = await pressIn(tab, how.at, how.enter, around);
  return press.said === null ? null : press;
}

/**
 * Where a press lands: `at` the point a click (`click`, or `down` where the pointer is) hits, or null for Enter or Space
 * or a typed new line, which press the control focus is on (`enter` for all but Space). Null for anything else.
 */
function pressOf(tab, name, req) {
  if (name === 'mouse' && (req?.action === 'click' || req?.action === 'down')) return { at: req.action === 'click' ? { x: Number(req.x), y: Number(req.y) } : { x: tab.mouse.x, y: tab.mouse.y }, enter: false };
  if (name === 'keyboard' && ((req?.action === 'press' && ['Enter', ' ', 'Space'].includes(req.key)) || (req?.action === 'type' && /[\r\n]/.test(String(req.text ?? ''))))) return { at: null, enter: req.key !== ' ' && req.key !== 'Space' };
  return null;
}

/**
 * What a click, Enter or Space, or a typed new line would press now, whether or not it sends, read as `submitIn` reads
 * it: `{ said, row, name, node }`, `said` its name, null when it sends nothing, or UNREADABLE, `name` a button's whole
 * name (`buttonAt`). Read when a press is asked about and again right before a Yes presses it (control.js): a row that
 * changed meanwhile is not pressed. Null for anything else.
 */
export async function pressedNow(name, req, around = (look) => look()) {
  const tab = walk;
  const how = tab ? pressOf(tab, name, req) : null;
  return how ? pressIn(tab, how.at, how.enter, around) : null;
}

/** A press at `at`, or a key's at the focus (`at` null), read: `{ said, row, name, node }`, `node` the one pressed. */
async function pressIn(tab, at, enter, around) {
  // A click: from the node Chrome hits, inside closed shadow roots too (cross-model read), read in the walk's own world.
  // A key: from the deepest node focus is on. One it can't reach from there (in a frame) is asked about.
  const found = await around(() => (at ? clickedControl(tab, at) : focusedControl(tab, enter))).catch(() => null);
  // Unreadable, or a control it can't read into: asked about, as the person can see what it is.
  if (!found || found.value === '\u0000unread') return { said: UNREADABLE, row: '', name: '', node: found?.node };
  return { said: typeof found.value === 'string' && found.value ? found.value : null, row: typeof found.row === 'string' ? found.row : '', name: typeof found.name === 'string' ? found.name : '', node: found.node };
}

/** `submitsAt` on the node Chrome hits at `at`, as the walk's own world sees it, with its row (`rowAt`). */
async function clickedControl(tab, at) {
  let hit = await nodeAt(at.x, at.y);
  await inLookout('0');
  const stage = await stageNow();
  if (!stage || (hit.backendNodeId !== stage.owner && hit.frameId !== stage.frameId)) {
    const { object } = await cmd('DOM.resolveNode', { backendNodeId: hit.backendNodeId, executionContextId: tab.lookout.context });
    return controlOf(object.objectId, hit.backendNodeId, '{ x: 0, y: 0 }, false');
  }
  // On the stage: the control it hits there, so a harmless press goes unasked and a delete is asked about by its name.
  if (stage.session) hit = await nodeAt(at.x - stage.x, at.y - stage.y, stage.to);
  const { object } = await stage.to('DOM.resolveNode', { backendNodeId: hit.backendNodeId, executionContextId: await stageWorld(stage, LOOKOUT) });
  return controlOf(object.objectId, `${stage.frameId}/${hit.backendNodeId}`, '{ x: 0, y: 0 }, false', stage.to);
}

/** `submitsAt` on the deepest node focus is on (`DEEPEST_FOCUS`), as the walk's own world sees it, with its row. */
async function focusedControl(tab, enter) {
  await inLookout('0');
  const stage = await stageNow();
  const there = stage && (await focusOnStage(stage)) ? stage : null;
  const to = there?.to ?? cmd;
  const { result } = await to('Runtime.evaluate', { expression: DEEPEST_FOCUS, contextId: there ? await stageWorld(there, LOOKOUT) : tab.lookout.context, returnByValue: false });
  // Focus on nothing presses nothing.
  if (!result?.objectId) return result?.subtype === 'null' ? { value: null, row: '' } : null;
  let node;
  try {
    ({ node } = await to('DOM.describeNode', { objectId: result.objectId }));
  } catch (err) {
    await to('Runtime.releaseObject', { objectId: result.objectId }).catch(() => undefined);
    throw err;
  }
  return controlOf(result.objectId, there ? `${there.frameId}/${node?.backendNodeId}` : node?.backendNodeId, `null, ${enter === true}`, to);
}

/** `submitsAt(args, this)`, `rowAt(this)` and `buttonAt(this)` on the node `objectId` holds, released after: `{ value, row, name, node }`. */
async function controlOf(objectId, node, args, to = cmd) {
  try {
    const { result, exceptionDetails } = await to('Runtime.callFunctionOn', { objectId, functionDeclaration: `function () { return { said: (${submitsAt})(${args}, this), row: (() => { try { return (${rowAt})(this); } catch { return ''; } })(), name: (() => { try { return (${buttonAt})(this); } catch { return ''; } })() }; }`, returnByValue: true });
    return exceptionDetails ? null : { value: result?.value?.said, row: result?.value?.row, name: result?.value?.name, node };
  } finally {
    await to('Runtime.releaseObject', { objectId }).catch(() => undefined);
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
async function pageOffset(to = cmd) {
  const metrics = await to('Page.getLayoutMetrics');
  return { x: Number(metrics?.cssVisualViewport?.pageX) || 0, y: Number(metrics?.cssVisualViewport?.pageY) || 0 };
}
/** Chrome's hit test at viewport point (x, y) of the page, or of the frame whose target `to` sends to. */
async function nodeAt(x, y, to = cmd) {
  await to('DOM.getDocument', { depth: 0 });
  const offset = await pageOffset(to);
  return to('DOM.getNodeForLocation', { x: Math.round(x + offset.x), y: Math.round(y + offset.y), includeUserAgentShadowDOM: true });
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
 * The sites whose frames the walk's hand and keys may reach. On a page of its first site, never a site the person only
 * let it visit; on the person's own tab, every site it is on, as ever.
 */
const reachable = () => (walk.goes && !lookOnly() ? walk.writable : walk.allowed);

/**
 * The walked page's stage now (stage.js), or null: a frame straight in the page that fills its window, on a named website
 * that is no sign-in and no page of ours, and that is what the window shows at its middle. Only on a site the walk may
 * change things on, never one it only looks at, and never for the person's own agent, whose reach is agent.js's. Its site
 * is settled the first time it is seen on a document: a frame that then goes to another site is a stage no more.
 * `{ frameId, origin, to, session, owner, x, y, view, zoom }`: `to` sends to the target it runs in, `x` and `y` its corner.
 */
async function stageNow() {
  const tab = walk;
  if (!tab || tab.agent || !tab.mainFrame || lookOnly()) return null;
  try {
    const { frameTree } = await cmd('Page.getFrameTree');
    const held = [...(tab.frameTargets ?? [])].map(([session, own]) => ({ frameId: own.targetId, session }));
    const frames = [...(frameTree.childFrames ?? []).map(({ frame }) => ({ frameId: frame.id, session: null, frame })), ...held];
    if (!frames.length) return null;
    // In the walk's own world, made again where the document has changed since.
    const { zoom = 1, ...view } = (await inLookout('({ width: innerWidth, height: innerHeight, zoom: visualViewport.scale })'))?.value ?? {};
    if (!view.width || walk !== tab) return null;
    await cmd('DOM.getDocument', { depth: 0 });
    for (const { frameId, session, frame } of frames) {
      // Owned by an element of the page itself: a frame inside another frame has no owner here.
      const owner = (await cmd('DOM.getFrameOwner', { frameId }).catch(() => null))?.backendNodeId;
      const quad = owner && (await cmd('DOM.getBoxModel', { backendNodeId: owner }).catch(() => null))?.model?.content;
      // Too small to be one, as most frames are: nothing more is asked of it.
      if (!quad || !stageBox(quad, { width: quad[2] - quad[0], height: quad[5] - quad[1] }, view)) continue;
      // As `cmd` is: nothing more reaches the frame once the walk is ending.
      const to = session ? async (method, params) => {
        if (walk !== tab || tab.ending) throw fail('OutingClosed', 'no tab is open');
        return sendTo(tab.tabId, session)(method, params);
      } : cmd;
      const now = frame ?? (await to('Page.getFrameTree').catch(() => null))?.frameTree?.frame;
      const origin = now?.securityOrigin;
      if (!origin || webOrigin(now.url) !== origin || tab.refused?.has(origin) || isSignInPage(now.url) || isOwnPage(now.url)) continue;
      const world = await stageWorld({ frameId, to }, LOOKOUT);
      const inner = (await to('Runtime.evaluate', { expression: '({ width: innerWidth, height: innerHeight })', contextId: world, returnByValue: true })).result?.value;
      const at = stageBox(quad, inner, view, 1);
      if (!at) continue;
      const mid = await nodeAt(view.width / 2, view.height / 2);
      if (mid.backendNodeId !== owner && mid.frameId !== frameId) continue;
      if (tab.stage?.loader !== tab.loader) tab.stage = { loader: tab.loader, frameId, origin };
      if (tab.stage.frameId !== frameId || tab.stage.origin !== origin || walk !== tab) return null;
      return { frameId, origin, to, session, owner, ...at, view, zoom };
    }
  } catch { /* between documents: none */ }
  return null;
}
/** The stage's own copy of the world `worldName`: the same one each time, on one document. */
const stageWorld = async ({ frameId, to }, worldName) => (await to('Page.createIsolatedWorld', { frameId, worldName })).executionContextId;
/** An expression for the stage, run only where its document is still the site the stage was found on: else `MOVED`. */
const MOVED = 'stage-moved';
const whileThere = (stage, source) => `self.origin !== ${JSON.stringify(stage.origin)} ? ${JSON.stringify(MOVED)} : ${source}`;
/** `inLookout` on the stage: `{ value }`, or null when it could not be run. */
async function onStage(stage, expression) {
  try {
    const { result, exceptionDetails } = await stage.to('Runtime.evaluate', { expression: whileThere(stage, expression), contextId: await stageWorld(stage, LOOKOUT), returnByValue: true });
    return exceptionDetails || result?.value === MOVED ? null : { value: result?.value };
  } catch { return null; }
}
/** Whether window point (x, y) is the stage's, as Chrome hit-tests it: false under anything the page draws over it. */
async function pointOnStage(stage, x, y) {
  const hit = await nodeAt(x, y);
  return hit.backendNodeId === stage.owner || hit.frameId === stage.frameId;
}
/**
 * The stage at window point (x, y) when it runs in a process of its own, else null: the pointer's events go straight to
 * it. Sent to the tab, they reach the frame only while the tab shows: in one behind another tab, Chrome gives them to
 * the page round the frame, so nothing in it was clicked (measured on Chrome for Testing 158). Keys follow focus there.
 */
async function stageUnder(x, y) {
  const stage = await stageNow();
  return stage?.session && (await pointOnStage(stage, x, y).catch(() => false)) ? stage : null;
}
/** Whether focus is in the stage: the page's own focus is then the frame's element, through open shadow roots. */
const PAGE_FOCUS = '(() => { let el = document.activeElement; while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement; return el; })()';
async function focusOnStage(stage) {
  const { result } = await cmd('Runtime.evaluate', { expression: PAGE_FOCUS, contextId: walk.lookout.context, returnByValue: false });
  if (!result?.objectId) return false;
  try {
    return (await cmd('DOM.describeNode', { objectId: result.objectId })).node?.backendNodeId === stage.owner;
  } finally {
    await cmd('Runtime.releaseObject', { objectId: result.objectId }).catch(() => undefined);
  }
}
/** `inLookout` where focus is: on the stage when it has it, else on the page. */
async function whereFocusIs(expression) {
  const stage = await stageNow();
  return stage && (await focusOnStage(stage).catch(() => false)) ? onStage(stage, expression) : inLookout(expression);
}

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
  // The stage counts as the page: its own document alone, by its frame, so what it holds from other sites stays refused.
  const stage = await stageNow();
  const mine = (frameId) => reachable().includes(originOf(frameId)) || (stage !== null && frameId === stage.frameId && originOf(frameId) === stage.origin);
  const off = await hitIn(cmd, await nodeAt(x, y), x, y, originOf, path, mine);
  return { off, node: path.join('/') };
}
/** How deep frames in processes of their own are followed: one deeper is refused. */
const FRAME_DEPTH = 4;
/** `frameAt` at one level: `at` is what `to`'s document hit at its viewport point (x, y). */
async function hitIn(to, at, x, y, originOf, path, mine) {
  path.push(at.backendNodeId);
  if (!mine(at.frameId)) return originOf(at.frameId);
  const { node } = await to('DOM.describeNode', { backendNodeId: at.backendNodeId });
  if (!holdsFrame(node)) return null;
  if (!mine(node.frameId)) return originOf(node.frameId);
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
  return hitIn(sub, hit, ix, iy, originOf, path, mine);
}
/** The widest scrollbar a frame's layout viewport leaves out of its box, in CSS pixels. */
const SCROLLBAR_PX = 20;

/** The deepest element focus is on, through open shadow roots and same-origin frames, as far as a page script can see (cross-model read). */
const DEEPEST_FOCUS = `(() => { let el = document.activeElement; for (;;) {
      if (el && el.shadowRoot && el.shadowRoot.activeElement) { el = el.shadowRoot.activeElement; continue; }
      const tag = String(el?.localName ?? '').toLowerCase();
      if (['iframe', 'frame', 'object', 'embed'].includes(tag)) { let inner = null; try { inner = el.contentDocument; } catch { inner = null; } if (inner && inner.activeElement) { el = inner.activeElement; continue; } }
      return el; } })()`;

/**
 * Whether a key would go somewhere the walk can't see: the deepest element focus is on (through open shadow roots) holds
 * a closed shadow root, whose inside no page script can read (a card field, a frame), or is a frame not on the walk's
 * own sites now. Read through Chrome's own DOM, which sees closed roots. Unknown is hidden.
 */
async function focusHidden() {
  const tab = walk;
  let objectId = null;
  let to = cmd;
  try {
    await inLookout('0');
    let world = tab.lookout.context;
    // Focus in the stage: read there, by the same rule.
    const stage = await stageNow();
    if (stage && (await focusOnStage(stage))) [to, world] = [stage.to, await stageWorld(stage, LOOKOUT)];
    ({ result: { objectId } } = await to('Runtime.evaluate', { expression: DEEPEST_FOCUS, contextId: world, returnByValue: false }));
    if (!objectId) return false;
    const { node } = await to('DOM.describeNode', { objectId, depth: 1, pierce: true });
    if ((node.shadowRoots ?? []).some((root) => root.shadowRootType === 'closed')) return true;
    if (holdsFrame(node)) return !reachable().includes((await framesNow())(node.frameId));
    return false;
  } catch {
    return true;
  } finally {
    if (objectId) await to('Runtime.releaseObject', { objectId }).catch(() => undefined);
  }
}

function focusListAt(x, y) {
  const list = document.elementFromPoint(x, y)?.closest('select');
  if (!list || list.multiple || list.size > 1 || list.disabled) return false;
  list.focus();
  return true;
}
/** Whether focus is in a field a key could change: its text, its number, its choice. */
function inField() {
  let el = document.activeElement;
  for (;;) {
    const inner = el?.shadowRoot?.activeElement ?? (el instanceof HTMLIFrameElement ? el.contentDocument?.activeElement : null);
    if (!inner) break;
    el = inner;
  }
  return Boolean(el) && (/^(input|textarea|select)$/i.test(el.tagName) || el.isContentEditable === true || el.ownerDocument.designMode === 'on'
    || /^(textbox|searchbox|combobox|listbox|slider|spinbutton|checkbox|radio|switch)$/i.test(el.getAttribute('role') ?? ''));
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
// Continue, as a false alarm there must not hold a walk for the page's life. `strict`: as if Continue was never pressed.
const signInShows = (tab, seen, strict = false) => isSignInPage(tab.url) || seen?.status === 401 || seen?.filled === true || ((signingIn(seen) || mayRead(tab, seen)) && (strict || !tab.past || tab.past !== tab.url));

/** Whom to tell of a sign-in (control.js pauses the walk). Told synchronously, so the pause holds before anything else is done. */
let spotted = () => undefined;
export function onSignIn(listener) { spotted = listener; }

/** How often, and how far apart, a page between documents is read again before it counts as unreadable. */
const READS = 5;
const READ_GAP_MS = 100;

/**
 * Whether the walked tab is at a sign-in right now: by its address, or by what the page shows. Null when the page
 * could not be read, even after a few tries: nothing is taken of a page the walk cannot check. `strict`: a password
 * field still on a page Continue was pressed at counts too.
 */
export async function signInNow({ strict = false } = {}) {
  for (let tries = 0; tries < READS; tries++) {
    if (!walk) return false;
    // Pushed off the tab (`lost`): nothing to read until the walk is back on it.
    if (walk.lost) return null;
    if (isSignInPage(walk.url)) return true;
    const seen = await look();
    if (seen) return signInShows(walk, seen, strict);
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
  if (personOpened(url, walk)) walk.handled ??= 'address';
  void endWalk({ event: 'stopped', by: 'guard', url: redactWalkUrl(String(url)).slice(0, 500) }, 'left-site');
}

chrome.debugger?.onEvent.addListener((source, method, params) => {
  if (!walk || source.tabId !== walk.tabId) return;
  if (walk.emptying && !emptying(walk, source, method, params)) return;
  // A frame's own target: answered as a frame's (`frameEvent`).
  if (source.sessionId) { frameEvent(source.sessionId, method, params); return; }
  if (method === 'Target.attachedToTarget') { void frameAttached(params); return; }
  // A frame's target gone (it moved to another process, or away): forgotten whole, so a frame now elsewhere is never
  // judged by where its old target was (cross-model read).
  if (method === 'Target.detachedFromTarget') { frameGone(walk, params.sessionId); return; }
  // Paused, the network is not heard: it stays on only so the service-worker bypass holds (`watchNetwork`).
  if (hush && method.startsWith('Network.')) return;
  // The tab as it was when the event came: one that shows the tab off its site ends the walk mid-way through.
  const watchers = walk.watchers;
  const tell = (event) => { for (const listener of watchers) listener(event); };
  for (const hook of hooks.event) hook(method, params);
  switch (method) {
    case 'Fetch.requestPaused': {
      const tab = walk;
      const artifactPass = opensArtifact(tab, params);
      // Decided as it arrives, before anything below can pause the walk: a write that came with the cause of a pause is not the person's.
      const holds = holding(tab, Date.now()) && !artifactPass;
      const atSignIn = driver.by === 'sign-in';
      // Whether the walk was already held at a sign-in when this was asked: only then is it the person's (or the
      // page's), never the walk's own doing, and only then may it reach a sign-in page.
      const signIn = heldAtSignIn && isSignInPage(params.request?.url) ? [new URL(params.request.url).origin] : [];
      const top = params.resourceType === 'Document' && params.frameId === tab.mainFrame;
      // A frame's page, before it loads: its host joins what the network rules hold (net-hold.js ELSEWHERE_OUT), so a
      // shared worker it starts never runs ahead of them. Its request waits for that; one the rules can't take ends the walk.
      const ready = params.resourceType === 'Document' && !top ? Promise.all([frameLoads(tab, params.request?.url), artifactAt(tab, params.frameId, params.request?.url)]) : Promise.resolve();
      // A consent page, while the person's own agent has the tab or is paused at a sign-in: refused as a site it may
      // not be on. The person may, once they take the tab over.
      const consent = tab.agent && top && driver.by !== 'takeover' && isConsentPage(params.request?.url);
      const allowed = consent ? [] : signIn.length ? [...tab.allowed, ...signIn] : tab.allowed;
      // A free walk's page may write to any origin but our own pages (guard.js `verdict`), from its own site: never a form
      // the top of the page sends off the site, nor anything on another site the person let it go to, where it only looks.
      const writable = [...tab.writable, ...signIn, ...(artifactPass || (!top && writesFreely(tab, params)) ? [webOrigin(params.request?.url)] : [])];
      // A sign-in page asked for: paused before the guard answers, whatever it answers; unless the person is the one
      // signing in.
      if (!heldAtSignIn && top && isSignInPage(params.request?.url)) spotted();
      // Another site, on a walk that may ask (`mayGo`): held until the person says whether it may go there.
      // A form sent to it is never asked about; a question that fails leaves the move refused.
      const asks = top && (tab.adopted || tab.goes) && !heldAtSignIn && reads(params) && !onSite(params.request?.url, allowed);
      const asking = asks ? mayGo(params.request.url).catch(() => false) : ready;
      // Not once the walk is ending: a frame's page whose host the rules couldn't take never loads (cross-model read).
      // Nor a move of a journey's own tab that was not let go on, its site allowed by then or not (`mayGo`).
      void asking.then((went) => (walk !== tab || (tab.ending && !tab.emptying) ? undefined : held(sendTo(tab.tabId), params, tab.mainFrame, asks && tab.goes && !went ? [] : allowed, writable, (url) => {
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
      if (params.name === SECRET_SEEN && typeof params.payload === 'string') {
        let parsed = null;
        try { parsed = JSON.parse(params.payload); } catch { /* plain string */ }
        if (parsed && typeof parsed === 'object' && typeof parsed.value === 'string') {
          const key = `${params.executionContextId ?? 0}:${String(parsed.id ?? '')}`;
          learnLiveWalkSecret(key, parsed.value, Boolean(parsed.settled), walk);
        } else {
          learnWalkSecret(params.payload, walk);
        }
        break;
      }
      // The walk sends no input while paused: a press or key then, not one of its own still being answered, is the person's.
      if (params.name === FELT && driver.by === 'sign-in' && ownInput.busy === 0 && Date.now() - ownInput.at > OWN_INPUT_MS) {
        touched = Date.now();
        // The network rules follow both ways: down now, up again as the window lapses (net-hold.js).
        void heldMayChange();
        setTimeout(() => void heldMayChange(), INPUT_WINDOW_MS + 1);
      }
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
      fromNewTab(params);
      break;
    }
    case 'Page.frameAttached':
      if (lookOnly()) (walk.lookedAt ??= new Set()).add(params.frameId);
      break;
    case 'Page.frameDetached':
      // Not one that only moves to a process of its own: its target speaks for it from then on.
      if (params.reason !== 'swap') void artifactAt(walk, params.frameId);
      break;
    case 'Page.frameNavigated':
      // A frame in the page's own process: where it is now, a page that asked for nothing (about:blank) included.
      if (params.frame.parentId) { void artifactAt(walk, params.frame.id, params.frame.url); break; }
      noArtifacts(walk);
      if (lookOnly()) walk.leftAt = Date.now();
      walk.mainFrame = params.frame.id;
      walk.loader = params.frame.loaderId;
      noteDocument(walk, params);
      // What the page before was still loading went with it, and Chrome does not always say so: only what the new
      // document asked for is the network being busy.
      for (const [id, loader] of walk.inflight) if (loader !== params.frame.loaderId) walk.inflight.delete(id);
      if (walk.requests) for (const [id, req] of walk.requests) if (req.loaderId !== params.frame.loaderId) walk.requests.delete(id);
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
    case 'Runtime.executionContextCreated': {
      const ctx = params.context;
      if (walk.agent && ctx && Number.isInteger(ctx.id)) {
        walk.contexts.set(ctx.id, { origin: webOrigin(ctx.origin), isDefault: ctx.auxData?.isDefault !== false });
      }
      break;
    }
    case 'Runtime.executionContextDestroyed':
      if (walk.contexts) walk.contexts.delete(params.executionContextId);
      break;
    case 'Runtime.executionContextsCleared':
      walk.contexts?.clear();
      break;
    case 'Runtime.consoleAPICalled':
      if (walk.agent && (params.type === 'error' || params.type === 'assert') && allowedContext(walk, params.executionContextId)) {
        const frame = params.stackTrace?.callFrames?.[0];
        recordConsole(walk, params.type, formatConsoleArgs(params.args, walkMatcher(walk)), frame?.url, frame?.lineNumber);
      }
      break;
    case 'Runtime.exceptionThrown':
      if (walk.agent && allowedContext(walk, params.exceptionDetails?.executionContextId)) {
        const d = params.exceptionDetails ?? {};
        const desc = d.exception?.description ? String(d.exception.description).split('\n')[0] : '';
        const msg = redactText(desc && (!d.text || desc.includes(d.text)) ? desc : [d.text, desc].filter(Boolean).join(': '), undefined, walkMatcher(walk));
        const frame = d.stackTrace?.callFrames?.[0];
        recordConsole(walk, 'exception', msg, d.url || frame?.url, Number.isInteger(d.lineNumber) ? d.lineNumber : frame?.lineNumber);
      }
      break;
    case 'Network.requestWillBeSent':
      walk.inflight.set(params.requestId, params.loaderId);
      if (walk.agent && !blind(walk) && params.request?.url) {
        if (walk.requests.size >= REQUEST_CAP) walk.requests.delete(walk.requests.keys().next().value);
        walk.requests.set(params.requestId, { method: params.request.method, url: params.request.url, type: params.type, loaderId: params.loaderId });
      }
      break;
    case 'Network.responseReceived':
      if (params.type === 'Document' && params.frameId === walk.mainFrame) {
        walk.statuses.set(params.loaderId, params.response.status);
        if (asksForPassword(params.response)) spotted();
      }
      if (walk.agent && !blind(walk) && params.response?.status >= 400) {
        const req = walk.requests?.get(params.requestId);
        if (req) {
          recordNetworkFailure(walk, {
            method: req.method ?? 'GET',
            url: params.response.url || req.url,
            status: params.response.status,
            statusText: params.response.statusText,
            type: params.type || req.type,
          });
        }
      }
      break;
    case 'Network.loadingFinished':
      walk.inflight.delete(params.requestId);
      walk.requests?.delete(params.requestId);
      if (walk.inflight.size === 0) walk.quietSince = Date.now();
      break;
    case 'Network.loadingFailed': {
      walk.inflight.delete(params.requestId);
      const req = walk.requests?.get(params.requestId);
      walk.requests?.delete(params.requestId);
      if (walk.agent && !blind(walk) && !params.canceled && req?.url) {
        recordNetworkFailure(walk, {
          method: req.method,
          url: req.url,
          status: null,
          type: params.type || req.type,
          error: params.errorText || 'failed',
        });
      }
      if (walk.inflight.size === 0) walk.quietSince = Date.now();
      break;
    }
    case 'Page.javascriptDialogOpening': {
      // A native dialog holds every later command on the tab until it is answered. An alert has only OK. A confirm is
      // accepted only while the press or key the person just said Yes to is being sent (control.js `saidYes`, `pressing`),
      // and only once: it is that deed's own "Are you sure?". Any other confirm, every prompt and every leave-page dialog
      // is dismissed.
      const yes = params.type === 'confirm' && walk.pressing != null && walk.saidYes === walk.pressing;
      if (yes) walk.saidYes = null;
      const accepted = params.type === 'alert' || yes;
      chrome.debugger.sendCommand({ tabId: walk.tabId }, 'Page.handleJavaScriptDialog', { accept: accepted }).catch(() => undefined);
      say({ event: 'dialog', type: params.type, message: redactWalkText(String(params.message)).slice(0, 200), accepted });
      break;
    }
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
  clearWalkSecrets(tab);
  if (!tab.emptying) say({ event: 'detached', reason, writes: writesOf(tab) });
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
  if (tab.emptying) return;
  tab.lookout = null;
  tab.reader = null;
  // Its frames' targets went with the debugger: judged afresh when it comes back, never by where they were (cross-model read).
  tab.frames?.clear();
  tab.frameTargets?.clear();
  noArtifacts(tab);
  tab.contexts?.clear();
  tab.requests?.clear();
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

/**
 * A new tab the walk's own click or key opened on its own site (a link to a new tab, `window.open`): the walked tab
 * goes there itself, and the new tab is closed as every popup is. The walk keeps its one tab, so its guard, its film
 * and its end stay as they were. Never one opened while paused, taken over or going back, nor one to another site.
 */
function follows({ url, userGesture }) {
  if (!walk || hush || driver.by !== null || walk.goingBack || userGesture !== true) return false;
  return Date.now() - walk.lastInputAt <= ASK_AFTER_INPUT_MS && onSite(url, walk.allowed, walk.agent);
}

/**
 * The walked tab goes where a new tab was opened to, if it may (`follows`). To another site, in a tab the walk opened
 * and may ask from (`goes`), the person is asked first, as for a link in the walked tab. Never a sign-in: that is theirs.
 */
function fromNewTab(params) {
  const tab = walk;
  const go = () => cmd('Page.navigate', { url: params.url });
  if (follows(params)) void go().catch(() => undefined);
  else if (tab?.goes && driver.by === null && params.userGesture === true && !isSignInPage(params.url)) {
    void mayGo(params.url).then((yes) => (yes && walk === tab ? go() : undefined)).catch(() => undefined);
  }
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

/**
 * `clickByText` on a site the walk only looks at: what the name finds is pressed only when it is a link, or stands in
 * one with no control between. Else `false`. Searched for once: a second search could find another, as the first scrolls
 * the page. The element it chose is the one it scrolls to, heard in the walk's own world, where the page can't reach.
 */
const linkOnly = `(wanted, opts) => {
  const find = ${helpers.clickByText};
  const { scrollIntoView } = Element.prototype;
  let link = null;
  Element.prototype.scrollIntoView = function (how) { link = this; return scrollIntoView.call(this, how); };
  let at;
  try { at = find(wanted, { ...opts, locateOnly: true }); } finally { Element.prototype.scrollIntoView = scrollIntoView; }
  if (!at) return at;
  for (; link; link = link.parentElement) {
    if (/^(?:input|select|textarea|label|button|summary)$/i.test(link.tagName) || /button|checkbox|radio|switch|option|slider|box$/i.test(link.getAttribute('role') ?? '')) return false;
    if (link instanceof HTMLAnchorElement && link.hasAttribute('href')) break;
  }
  if (!link || link.protocol === 'javascript:') return false;
  link.click();
  return at;
}`;

/**
 * A page helper on a page with a stage (stage.js `routeOf`): run in the stage's own copy of the server's world, its points
 * the window's going in and coming out. Null when the page itself is to answer, as with no stage: the helper is the
 * page's, what it is about is on the page round the stage, or the stage has nothing by that name.
 */
async function evaluateOnStage(req, at) {
  const tab = walk;
  const route = typeof req.helper === 'string' ? routeOf(req.helper) : null;
  if (!route) return null;
  const armed = tab.armedOnStage === true;
  // Until it is armed there again: a press armed on the page is never read back from the stage.
  if (req.helper === 'armPress') tab.armedOnStage = false;
  await inLookout('0');
  let stage = await stageNow();
  if (!stage || fences !== at) return null;
  const args = Array.isArray(req.args) ? req.args : [];
  const point = args[0];
  const there = route === 'armed' ? armed
    : route === 'focus' || (route === 'point' && !Number.isFinite(point?.x)) ? await focusOnStage(stage)
      : route === 'point' ? await pointOnStage(stage, point.x, point.y) : true;
  if (req.helper === 'armPress') tab.armedOnStage = there;
  if (!there) return null;
  const source = await serverExpression({ ...req, args: intoStage(args, stage) });
  const contextId = await stageWorld(stage, READER);
  // Paused or taken over while its world was made: nothing is pressed or typed on the person's tab.
  overtaken(at);
  const { result, exceptionDetails } = await stage.to('Runtime.evaluate', { expression: whileThere(stage, source), contextId, returnByValue: true, awaitPromise: true, userGesture: true });
  if (result?.value === MOVED) {
    tab.armedOnStage = false;
    return null;
  }
  if (exceptionDetails) throw fail('Error', redactWalkText(String(exceptionDetails.exception?.description ?? exceptionDetails.text)).slice(0, 500));
  if (route === 'find' && foundNone(req.helper, result.value)) return null;
  if (req.helper === 'typeInto' && typeof result.value.typed === 'string') await markTyped(at);
  // Bringing a control into view can scroll the page round the stage too: its points are told from where the stage is now.
  if (req.helper === 'clickByText' || req.helper === 'typeInto') {
    const now = await stageNow();
    if (now) stage = now;
    // Only looked for, on a stage that is gone since: nothing was found there. One already pressed or typed into stands.
    else if (args[1]?.locateOnly === true) return null;
  }
  let value = outOfStage(req.helper, result.value, stage);
  // What the page draws over the stage there takes the press still to come: said as a control covered in the page is.
  if (req.helper === 'clickByText' && args[1]?.locateOnly === true && value.point && !value.covered && !(await pointOnStage(stage, value.point.x, value.point.y).catch(() => false))) value = { ...value, covered: 'the page around it' };
  if (route === 'both') {
    const expression = await serverExpression(req);
    const outside = await inReader(tab, (contextId) => cmd('Runtime.evaluate', { expression, contextId, returnByValue: true }));
    value = together(req.helper, value, outside.result?.value);
  }
  if (tab.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to read the page safely');
  return { value: redactWalkData(value) };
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
const FIELD_ROLES = new Set(['textbox', 'searchbox', 'combobox', 'checkbox', 'radio', 'switch', 'slider', 'spinbutton', 'listbox']);
const TEXT_ROLES = new Set(['textbox', 'searchbox', 'spinbutton']);
const TREE_ROOTS = new Set(['RootWebArea', 'WebArea']);
const TREE_SKIP = new Set(['InlineTextBox', 'LineBreak', 'ListMarker']);
const TREE_LANDMARKS = new Set(['banner', 'navigation', 'main', 'contentinfo', 'complementary', 'search', 'form', 'region']);
const TREE_BLOCKS = new Set(['paragraph', 'blockquote', 'article', 'listitem', 'row', 'table', 'list', 'caption', 'definition', 'term', 'note', 'dialog', 'alertdialog', 'treeitem']);
const TREE_WHOLE = new Set(['link', 'button', 'DisclosureTriangle', 'heading', 'image', 'img', 'tab', 'menuitem', 'menuitemcheckbox', 'menuitemradio', 'option', ...FIELD_ROLES]);
const axRaw = (v) => (typeof v?.value === 'string' ? v.value.replace(/\s+/g, ' ') : '');
const NON_TEXT_INPUT = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/;
const ORDINARY_TYPES = new Set(['email', 'search', 'url']);
const ORDINARY_AUTOCOMPLETE = new Set(['email', 'url', 'postal-code', 'street-address', 'address-line1', 'address-line2', 'address-level1', 'address-level2', 'country', 'country-name', 'name', 'given-name', 'family-name', 'organization', 'username', 'nickname']);
const ADDRESS_AUTOCOMPLETE = new Set(['postal-code', 'street-address', 'address-line1', 'address-line2', 'address-level1', 'address-level2', 'country', 'country-name']);
const PWD_SUBSTRING_ATTRS = ['name', 'id', 'placeholder', 'aria-label'];
const SECRET_MARKERS = new Set(['data-impeccable-secret-field', 'data-impeccable-secret-maybe']);
const TEXT_ATTRS = ['name', 'id', 'placeholder', 'aria-label', 'title', 'aria-description'];
const SIG_ATTRS = ['type', 'autocomplete', 'name', 'id', 'placeholder', 'aria-label', 'title', 'aria-description', 'data-impeccable-secret-field', 'data-impeccable-secret-maybe'];
const SECRET_TEXT_RE = /\b(?:pass\s*word|pass\s*phrase|pass\s*code|passwd|pwd|card\s*(?:number|num|no)|cc\s*(?:num(?:ber)?|no|code|exp(?:ir(?:y|ation))?|cvv|cvc|csc)|credit\s*card|debit\s*card|payment\s*card|card\s*expir(?:y|ation)|expir(?:y|ation)\s*(?:date|month|year)|card\s*security|security\s*code|cvv2?|cvc2?|csc|cardholder|one\s*time\s*(?:code|pass(?:word|code)?)|otp|2fa|mfa|totp|verification\s*code|auth(?:entication|orization)?\s*code|login\s*code|sign\s*in\s*code|confirmation\s*code|recovery\s*code|backup\s*code|pin\s*(?:code|number)|security\s*pin|enter\s*(?:your\s*)?pin|api\s*key|secret\s*key|access\s*token|auth\s*token|bearer\s*token|private\s*key|client\s*secret|webhook\s*secret|signing\s*secret|recovery\s*key|seed\s*phrase|social\s*security|ssn|tax\s*id|routing\s*number|bank\s*account(?:\s*number)?|iban)\b|passw/;
const SECRET_EXACT = new Set(['pin', 'cc', 'ccv', 'cid', 'cvn', 'pan', 'cvv', 'cvc', 'otp', 'ssn', 'iban']);
const CARD_EXPIRY_RE = /\b(?:card\s*expir(?:y|ation)|expir(?:y|ation)\s*(?:date|month|year)|cc\s*exp)\b/;
const MARKED_EXPR = "(() => { const out = []; const walk = (r) => { if (!r || !r.querySelectorAll) return; for (const el of r.querySelectorAll('[data-impeccable-secret-field],[data-impeccable-secret-maybe]')) out.push(el); for (const el of r.querySelectorAll('*')) if (el.shadowRoot) walk(el.shadowRoot); }; walk(document); return out.length ? out : null; })()";
/**
 * The states a secret field keeps: Chrome's own booleans and tokens, none the page's text. A field counted as one
 * unread (past the fields checked, or not described) still says whether it is checked, pressed, open or chosen.
 */
const SECRET_STATES = new Set(['focusable', 'focused', 'disabled', 'required', 'invalid', 'editable', 'readonly', 'hidden', 'multiline', 'checked', 'pressed', 'expanded', 'selected']);
const isFrameNode = (n) => (n.role?.value === 'Iframe' || n.role?.value === 'IframePresentational') && Number.isInteger(n.backendDOMNodeId);
const axStr = (v) => (typeof v?.value === 'string' ? v.value.replace(/\s+/g, ' ').trim() : '');
const axValStr = (v) => (typeof v?.value === 'string' ? v.value.replace(/\s+/g, ' ').trim() : typeof v?.value === 'number' && Number.isFinite(v.value) ? String(v.value) : '');
const axProp = (n, name) => n.properties?.find((p) => p.name === name)?.value?.value;
const isFieldNode = (n) => FIELD_ROLES.has(axStr(n.role)) || (axProp(n, 'editable') !== undefined && axProp(n, 'focusable') === true);
const isTextLikeRole = (n) => {
  const role = axStr(n.role);
  return TEXT_ROLES.has(role) || (role === 'combobox' && axProp(n, 'editable') !== undefined) || (axProp(n, 'editable') !== undefined && axProp(n, 'focusable') === true);
};

function normalizeSecretText(raw) {
  return String(raw ?? '')
    .normalize('NFKC')
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2')
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, ' ')
    .trim();
}

function matchesSecretText(raw) {
  const norm = normalizeSecretText(raw);
  return Boolean(norm) && (SECRET_EXACT.has(norm) || SECRET_TEXT_RE.test(norm));
}

function secretMarker(attrs) {
  for (let i = 0; i < attrs.length; i += 2) {
    if (SECRET_MARKERS.has(String(attrs[i]).toLowerCase())) return true;
  }
  return false;
}

function fieldSignature(node) {
  const attrs = node?.attributes ?? [];
  const map = new Map();
  for (let i = 0; i + 1 < attrs.length; i += 2) {
    const k = String(attrs[i]).toLowerCase();
    if (SIG_ATTRS.includes(k)) map.set(k, String(attrs[i + 1]));
  }
  return `${String(node?.nodeName ?? '').toUpperCase()}|${SIG_ATTRS.map((k) => `${k}=${map.has(k) ? map.get(k) : '\x00'}`).join('\x01')}`;
}

/** A field that may hold a password, payment card or one-time code, by its DOM attributes and Chrome's computed accessible name/description. */
function secretField(node, axName = '', axDescription = '', textLike = false, axGroup = '') {
  const attrs = node?.attributes ?? [];
  const attr = (name) => { for (let i = 0; i + 1 < attrs.length; i += 2) if (String(attrs[i]).toLowerCase() === name) return String(attrs[i + 1]); return ''; };
  if (secretMarker(attrs)) return true;
  const tag = String(node?.nodeName ?? '').toUpperCase();
  const type = attr('type').toLowerCase();
  if (tag === 'INPUT' && type === 'password') return true;
  const tokens = attr('autocomplete').toLowerCase().split(/\s+/);
  if (tokens.some((t) => t === 'current-password' || t === 'new-password' || t === 'one-time-code' || t.startsWith('cc-'))) return true;
  const isTextInput = (tag === 'INPUT' && !NON_TEXT_INPUT.test(type)) || tag === 'TEXTAREA' || (textLike && tag !== 'SELECT' && !NON_TEXT_INPUT.test(type));
  if (isTextInput) {
    if (PWD_SUBSTRING_ATTRS.some((name) => /passw|pwd/i.test(attr(name)))) return true;
    if (TEXT_ATTRS.some((name) => matchesSecretText(attr(name)))) return true;
    if (matchesSecretText(axName)) return true;
    if (!ORDINARY_TYPES.has(type) && !tokens.some((t) => ORDINARY_AUTOCOMPLETE.has(t)) && matchesSecretText(axDescription)) return true;
    if (!ORDINARY_TYPES.has(type) && !tokens.some((t) => ADDRESS_AUTOCOMPLETE.has(t)) && matchesSecretText(axGroup)) return true;
  } else if (tag === 'SELECT') {
    if ([...TEXT_ATTRS.map((name) => attr(name)), axName, axDescription, axGroup].some((v) => CARD_EXPIRY_RE.test(normalizeSecretText(v)))) return true;
  }
  return false;
}

function parentMapOf(nodes) {
  const parentOf = new Map();
  for (const n of nodes) for (const c of n.childIds ?? []) parentOf.set(c, n.nodeId);
  return parentOf;
}

function fieldContext(n, byId, parentOf) {
  const groups = [];
  let cur = parentOf.get(n.nodeId);
  for (let depth = 0; cur && depth < 6; depth++) {
    const p = byId.get(cur);
    if (!p) break;
    const role = axStr(p.role);
    if (TREE_ROOTS.has(role)) break;
    if (role === 'group' || role === 'fieldset') {
      const gn = axStr(p.name);
      if (gn) groups.push(gn);
    }
    cur = parentOf.get(cur);
  }
  return { name: axStr(n.name), desc: axStr(n.description), group: groups.join(' '), textLike: isTextLikeRole(n) };
}

function spliceSpans(text, spans) {
  if (!spans.length) return text;
  spans.sort((a, b) => a.start - b.start || b.end - a.end);
  const merged = [];
  for (const s of spans) {
    const prev = merged[merged.length - 1];
    if (!prev || s.start >= prev.end) merged.push({ ...s });
    else if (s.end > prev.end) { prev.end = s.end; if (s.label === '(hidden)') prev.label = '(hidden)'; }
  }
  let out = '', at = 0;
  for (const s of merged) { out += text.slice(at, s.start) + s.label; at = s.end; }
  return out + text.slice(at);
}

function redactAxValue(axVal, redact) {
  if (!axVal || typeof axVal !== 'object') return axVal;
  let changed = false;
  let value = axVal.value;
  if (typeof value === 'string') {
    const next = redact(value);
    if (next !== value) { value = next; changed = true; }
  } else if (typeof value === 'number' && Number.isFinite(value)) {
    const s = String(value);
    const next = redact(s);
    if (next !== s) { value = next; changed = true; }
  }
  let relatedNodes = axVal.relatedNodes;
  if (Array.isArray(relatedNodes)) {
    let rChanged = false;
    const nextRel = relatedNodes.map((rn) => {
      if (!rn || typeof rn !== 'object') return rn;
      let itemChanged = false;
      const next = { ...rn };
      if (typeof rn.text === 'string') {
        const t = redact(rn.text);
        if (t !== rn.text) { next.text = t; itemChanged = true; }
      }
      if (typeof rn.idref === 'string') {
        const idr = redact(rn.idref);
        if (idr !== rn.idref) { next.idref = idr; itemChanged = true; }
      }
      if (itemChanged) { rChanged = true; return next; }
      return rn;
    });
    if (rChanged) { relatedNodes = nextRel; changed = true; }
  }
  let sources = axVal.sources;
  if (Array.isArray(sources)) {
    let sChanged = false;
    const nextSrc = sources.map((src) => {
      if (!src || typeof src !== 'object') return src;
      const v = redactAxValue(src.value, redact);
      const av = redactAxValue(src.attributeValue, redact);
      const nsv = redactAxValue(src.nativeSourceValue, redact);
      const rn = Array.isArray(src.relatedNodes) ? redactAxValue({ relatedNodes: src.relatedNodes }, redact).relatedNodes : src.relatedNodes;
      if (v !== src.value || av !== src.attributeValue || nsv !== src.nativeSourceValue || rn !== src.relatedNodes) {
        sChanged = true;
        return { ...src, ...(v !== src.value ? { value: v } : {}), ...(av !== src.attributeValue ? { attributeValue: av } : {}), ...(nsv !== src.nativeSourceValue ? { nativeSourceValue: nsv } : {}), ...(rn !== src.relatedNodes ? { relatedNodes: rn } : {}) };
      }
      return src;
    });
    if (sChanged) { sources = nextSrc; changed = true; }
  }
  if (!changed) return axVal;
  return { ...axVal, value, ...(relatedNodes !== axVal.relatedNodes ? { relatedNodes } : {}), ...(sources !== axVal.sources ? { sources } : {}) };
}

function fieldGroupKey(n, byId, parentOf) {
  let cur = parentOf.get(n.nodeId);
  for (let depth = 0; cur && depth < 6; depth++) {
    const p = byId.get(cur);
    if (!p) break;
    const role = axStr(p.role);
    if (TREE_ROOTS.has(role)) break;
    if (role === 'group' || role === 'fieldset' || role === 'form') return p.nodeId;
    cur = parentOf.get(cur);
  }
  return parentOf.get(n.nodeId) ?? 'root';
}

/**
 * Learns confirmed typed secret values from a snapshot into the walk's lifetime store, including
 * 3-char CVVs/PINs and composite values joined from adjacent single-digit or split secret inputs.
 */
function learnConfirmedSecrets(nodes, byId, parentOf, confirmedTyped, tab = walk) {
  const localValues = new Set();
  const add = (raw) => {
    const v = String(raw ?? '').replace(/\s+/g, ' ').trim();
    if (v.length < 3 || MASK_ONLY_RE.test(v)) return;
    localValues.add(v);
    learnWalkSecret(v, tab);
  };
  const byField = tab ? (tab.secretByField ??= new Map()) : null;
  const shortRun = [];
  const flushShort = () => {
    if (shortRun.length >= 2) {
      if (shortRun.every((item) => item.v.length === 1)) {
        const joined = shortRun.map((item) => item.v).join('');
        if (joined.length >= 3 && joined.length <= 64) add(joined);
      }
      const byGroup = new Map();
      for (const item of shortRun) {
        const list = byGroup.get(item.group) ?? [];
        list.push(item.v);
        byGroup.set(item.group, list);
      }
      for (const parts of byGroup.values()) {
        if (parts.length >= 2) {
          const joined = parts.join('');
          if (joined.length >= 4 && joined.length <= 64) add(joined);
        }
      }
    }
    shortRun.length = 0;
  };
  for (const n of nodes) {
    if (!isFieldNode(n)) continue;
    if (!confirmedTyped.has(n.nodeId)) { flushShort(); continue; }
    let v = axValStr(n.value);
    if (v && !MASK_ONLY_RE.test(v)) {
      if (byField && Number.isInteger(n.backendDOMNodeId)) byField.set(n.backendDOMNodeId, v);
    } else if (byField && Number.isInteger(n.backendDOMNodeId)) {
      v = byField.get(n.backendDOMNodeId) ?? '';
    }
    if (!v || MASK_ONLY_RE.test(v)) { flushShort(); continue; }
    if (v.length >= 3) add(v);
    if (v.length <= 4) shortRun.push({ v, group: fieldGroupKey(n, byId, parentOf) });
    else flushShort();
  }
  flushShort();
  return localValues;
}

/**
 * Redacts remembered and current confirmed typed secret values echoed outside their field: across adjacent StaticText
 * runs (e.g. OTP slot divs), across sibling controls (e.g. split buttons), inside control labels, and inside nested
 * AX properties/sources/relatedNodes, while flushing at block/paragraph boundaries to avoid false matches.
 */
function redactCopiedSecrets(nodes, byId, secret, matcher, drop, under) {
  const patches = new Map();
  if (!matcher || matcher.empty) return patches;
  const { matchSpans, redact } = matcher;
  const hasControl = (id) => (byId.get(id)?.childIds ?? []).some((c) => {
    const n = byId.get(c);
    return Boolean(n && (secret.has(c) || isFieldNode(n) || TREE_WHOLE.has(axStr(n.role)) || axStr(n.role) === 'treeitem' || hasControl(c)));
  });
  const visited = new Set();
  let run = [];
  const flush = () => {
    const units = run; run = [];
    if (units.length < 2) return;
    const starts = [];
    const ends = [];
    let joined = '';
    for (const u of units) { starts.push(joined.length); joined += u.text; ends.push(joined.length); }
    const textRanges = [];
    const controlUnitSpans = new Map();
    for (const span of matchSpans(joined)) {
      const first = ends.findIndex((e) => e > span.start), last = ends.findIndex((e) => e >= span.end);
      if (first === -1 || last <= first) continue;
      const allText = units.slice(first, last + 1).every((u) => u.kind === 'text');
      if (allText) {
        const prev = textRanges[textRanges.length - 1];
        if (!prev || first > prev[1]) textRanges.push([first, last]); else if (last > prev[1]) prev[1] = last;
      } else {
        for (let i = first; i <= last; i++) {
          const s = Math.max(span.start, starts[i]) - starts[i];
          const e = Math.min(span.end, ends[i]) - starts[i];
          if (e <= s) continue;
          const list = controlUnitSpans.get(i) ?? [];
          list.push({ start: s, end: e, label: span.label });
          controlUnitSpans.set(i, list);
        }
      }
    }
    for (const [first, last] of textRanges) {
      patches.set(units[first].node.nodeId, { name: { value: redact(joined.slice(starts[first], ends[last])).trim() || '(hidden)' } });
      under(units[first].node.nodeId);
      for (let i = first + 1; i <= last; i++) { drop.add(units[i].node.nodeId); under(units[i].node.nodeId); }
    }
    for (const [i, localSpans] of controlUnitSpans) {
      const u = units[i];
      if (drop.has(u.node.nodeId)) continue;
      if (u.kind === 'text' && !u.text.trim()) {
        drop.add(u.node.nodeId);
        under(u.node.nodeId);
        continue;
      }
      const next = spliceSpans(u.text, localSpans).trim() || '(hidden)';
      patches.set(u.node.nodeId, { name: { value: next } });
      under(u.node.nodeId);
    }
  };
  const walkTree = (id) => {
    if (visited.has(id) || drop.has(id)) return;
    visited.add(id);
    const n = byId.get(id); if (!n) return;
    const role = axStr(n.role);
    if (TREE_SKIP.has(role)) return;
    if (secret.has(id) || isFieldNode(n)) { flush(); return; }
    if (role === 'StaticText') {
      if (!n.ignored) {
        const txt = axRaw(n.name);
        if (txt) run.push({ node: n, kind: 'text', text: txt });
      }
      return;
    }
    if (TREE_WHOLE.has(role)) {
      if (!hasControl(id)) {
        if (!n.ignored) {
          const txt = axRaw(n.name);
          if (txt) run.push({ node: n, kind: 'control', text: txt });
        }
        return;
      }
      for (const c of n.childIds ?? []) walkTree(c);
      return;
    }
    const boundary = TREE_BLOCKS.has(role) || role === 'Iframe' || role === 'IframePresentational' || TREE_LANDMARKS.has(role) || TREE_ROOTS.has(role);
    if (boundary) flush();
    for (const c of n.childIds ?? []) walkTree(c);
    if (boundary) flush();
  };
  if (nodes.length) walkTree(nodes[0].nodeId);
  for (const n of nodes) if (!visited.has(n.nodeId)) walkTree(n.nodeId);
  flush();
  for (const n of nodes) {
    if (drop.has(n.nodeId) || secret.has(n.nodeId)) continue;
    const patch = patches.get(n.nodeId) ?? {};
    let namePatched = Boolean(patch.name);
    for (const k of ['name', 'description', 'value']) {
      if (patch[k] || !n[k]) continue;
      const next = redactAxValue(n[k], redact);
      if (next !== n[k]) {
        patch[k] = typeof next.value === 'string' && next.value !== n[k].value ? { ...next, value: next.value.trim() || '(hidden)' } : next;
        if (k === 'name') namePatched = true;
      }
    }
    if (Array.isArray(n.properties) && n.properties.length) {
      let pChanged = false;
      const nextProps = n.properties.map((p) => {
        if (!p || !p.value) return p;
        const nv = redactAxValue(p.value, redact);
        if (nv !== p.value) { pChanged = true; return { ...p, value: nv }; }
        return p;
      });
      if (pChanged) patch.properties = nextProps;
    }
    if (!patch.name && !patch.description && !patch.value && !patch.properties) continue;
    patches.set(n.nodeId, patch);
    if (namePatched && (axStr(n.role) === 'StaticText' || (TREE_WHOLE.has(axStr(n.role)) && !hasControl(n.nodeId)))) under(n.nodeId);
  }
  return patches;
}

/** Runs walk-remembered secret redaction over an already-scrubbed AX snapshot (e.g. pages with no secret fields or cross-frame re-pass). */
function redactTreeSnapshot(nodes, tab = walk) {
  const matcher = walkMatcher(tab);
  if (!matcher || matcher.empty || !nodes?.length) return nodes;
  const byId = new Map(nodes.map((n) => [n.nodeId, n]));
  const secret = new Set(nodes.filter((n) => n.secret).map((n) => n.nodeId));
  const drop = new Set();
  const under = (id) => { for (const c of byId.get(id)?.childIds ?? []) if (!drop.has(c)) { drop.add(c); under(c); } };
  const patches = redactCopiedSecrets(nodes, byId, secret, matcher, drop, under);
  if (!patches.size && !drop.size) return nodes;
  return nodes
    .filter((n) => !drop.has(n.nodeId))
    .map((n) => {
      const childIds = n.childIds?.some((c) => drop.has(c)) ? n.childIds.filter((c) => !drop.has(c)) : n.childIds;
      const patch = patches.get(n.nodeId);
      if (!patch && childIds === n.childIds) return n;
      return { ...n, ...(patch ?? {}), ...(childIds !== n.childIds ? { childIds } : {}) };
    });
}

const hasSecretRelated = (nodes, secretBackends) => Boolean(nodes?.some((r) => Number.isInteger(r.backendDOMNodeId) && secretBackends.has(r.backendDOMNodeId)));

function valueRefsSecret(v, secretBackends) {
  if (!v) return false;
  if (hasSecretRelated(v.relatedNodes, secretBackends)) return true;
  return Boolean(v.sources?.some((s) => hasSecretRelated(s.relatedNodes, secretBackends) || hasSecretRelated(s.value?.relatedNodes, secretBackends) || hasSecretRelated(s.attributeValue?.relatedNodes, secretBackends) || hasSecretRelated(s.nativeSourceValue?.relatedNodes, secretBackends)));
}

const nodeLabelRefsSecret = (n, secretBackends) => valueRefsSecret(n.name, secretBackends) || valueRefsSecret(n.description, secretBackends) || valueRefsSecret(n.value, secretBackends);
const safeProperties = (properties) => properties?.filter((p) => SECRET_STATES.has(p.name) && !p.value?.relatedNodes && typeof p.value?.value !== 'number');

function roleOnly({ nodeId, ignored, role, backendDOMNodeId, properties }) {
  return { nodeId, ...(ignored !== undefined ? { ignored } : {}), ...(role !== undefined ? { role } : {}), ...(backendDOMNodeId !== undefined ? { backendDOMNodeId } : {}), properties: safeProperties(properties), childIds: [], secret: true };
}

function scrubWithheld({ nodeId, ignored, role, backendDOMNodeId, properties }, childIds) {
  return { nodeId, ...(ignored !== undefined ? { ignored } : {}), ...(role !== undefined ? { role } : {}), ...(backendDOMNodeId !== undefined ? { backendDOMNodeId } : {}), properties: safeProperties(properties), ...(childIds !== undefined ? { childIds } : {}), withheld: true };
}

/**
 * A tree without what a secret field holds: it keeps its role and its states alone. Its name and description go too, as
 * a page may set either from the secret, and so does the text inside it. A field whose element can't be described, or
 * whose classification changed across the read, counts as secret — hiding that field alone, never the rest of the page.
 */
async function withoutSecrets(nodes, { preCheck, markedIds, confirmedSecrets } = {}) {
  const byId = new Map(nodes.map((n) => [n.nodeId, n]));
  const parentOf = parentMapOf(nodes);
  const described = new Map();
  const describe = (backendNodeId) => {
    let pending = described.get(backendNodeId);
    if (!pending) {
      pending = cmd('DOM.describeNode', { backendNodeId }).then((r) => (r?.node?.nodeName ? r.node : null), () => null);
      described.set(backendNodeId, pending);
    }
    return pending;
  };
  const secret = new Set();
  const confirmedTyped = new Set();
  if (markedIds?.size) {
    for (const n of nodes) if (Number.isInteger(n.backendDOMNodeId) && markedIds.has(n.backendDOMNodeId)) secret.add(n.nodeId);
  }
  const fields = nodes.filter(isFieldNode);
  const ancestorBackends = new Set();
  await Promise.all(fields.map(async (n, i) => {
    let cur = parentOf.get(n.nodeId);
    for (let depth = 0; cur && depth < 12 && ancestorBackends.size < FIELDS_CHECKED; depth++) {
      const p = byId.get(cur);
      if (!p || TREE_ROOTS.has(axStr(p.role))) break;
      if (Number.isInteger(p.backendDOMNodeId)) ancestorBackends.add(p.backendDOMNodeId);
      cur = parentOf.get(cur);
    }
    if (i >= FIELDS_CHECKED || !Number.isInteger(n.backendDOMNodeId)) { secret.add(n.nodeId); return; }
    const pre = preCheck?.get(n.backendDOMNodeId);
    const node = await describe(n.backendDOMNodeId);
    const ctx = fieldContext(n, byId, parentOf);
    const matched = Boolean(node && secretField(node, ctx.name, ctx.desc, ctx.textLike, ctx.group));
    if (matched || pre?.confirmed) {
      confirmedSecrets?.add(n.backendDOMNodeId);
      if (node && String(node.nodeName).toUpperCase() !== 'SELECT' && ctx.textLike) confirmedTyped.add(n.nodeId);
    }
    if (!node || pre?.secret || (pre !== undefined && fieldSignature(node) !== pre.sig) || matched) {
      secret.add(n.nodeId);
    }
  }));
  if (ancestorBackends.size) {
    const markedAncestors = new Set();
    await Promise.all([...ancestorBackends].map(async (backendId) => {
      const node = await describe(backendId);
      if (node && secretMarker(node.attributes ?? [])) markedAncestors.add(backendId);
    }));
    if (markedAncestors.size) {
      for (const n of nodes) if (Number.isInteger(n.backendDOMNodeId) && markedAncestors.has(n.backendDOMNodeId)) secret.add(n.nodeId);
    }
  }
  const localValues = confirmedTyped.size ? learnConfirmedSecrets(nodes, byId, parentOf, confirmedTyped) : new Set();
  const matcher = walkMatcher(walk) ?? (localValues.size ? compileSecretMatcher(localValues) : null);
  if (!secret.size && (!matcher || matcher.empty)) return nodes;
  const drop = new Set();
  const under = (id) => { for (const c of byId.get(id)?.childIds ?? []) if (!drop.has(c)) { drop.add(c); under(c); } };
  for (const id of secret) under(id);
  const secretBackends = new Set();
  for (const id of [...secret, ...drop]) {
    const backend = byId.get(id)?.backendDOMNodeId;
    if (Number.isInteger(backend)) secretBackends.add(backend);
  }
  const patches = matcher && !matcher.empty ? redactCopiedSecrets(nodes, byId, secret, matcher, drop, under) : new Map();
  return nodes
    .filter((n) => !drop.has(n.nodeId))
    .map((n) => {
      if (secret.has(n.nodeId)) return roleOnly(n);
      const childIds = n.childIds?.some((c) => drop.has(c)) ? n.childIds.filter((c) => !drop.has(c)) : n.childIds;
      if (secretBackends.size && nodeLabelRefsSecret(n, secretBackends)) return scrubWithheld(n, childIds);
      const patch = patches.get(n.nodeId);
      const baseProps = patch?.properties ?? n.properties;
      const hasSecretProp = secretBackends.size > 0 && Boolean(baseProps?.some((p) => valueRefsSecret(p.value, secretBackends)));
      if (!patch && !hasSecretProp && childIds === n.childIds) return n;
      return {
        ...n,
        ...(patch ?? {}),
        ...(childIds !== n.childIds ? { childIds } : {}),
        ...(hasSecretProp ? { properties: baseProps?.filter((p) => !valueRefsSecret(p.value, secretBackends)) } : {}),
      };
    });
}

async function findMarkedBackends(frameId) {
  const out = new Set();
  const tab = walk;
  let contextId;
  if (frameId) {
    contextId = (await cmd('Page.createIsolatedWorld', { frameId, worldName: READER }).catch(() => null))?.executionContextId;
    if (contextId === undefined) return out;
  } else if (tab?.mainFrame) {
    if (tab.reader?.loader !== tab.loader) {
      const created = await cmd('Page.createIsolatedWorld', { frameId: tab.mainFrame, worldName: READER }).catch(() => null);
      if (created?.executionContextId !== undefined) tab.reader = { loader: tab.loader, context: created.executionContextId };
    }
    contextId = tab.reader?.context;
  }
  const evalRes = await cmd('Runtime.evaluate', { expression: MARKED_EXPR, ...(contextId !== undefined ? { contextId } : {}), returnByValue: false }).catch(() => null);
  const res = evalRes?.result;
  if (!res?.objectId || res.subtype !== 'array') return out;
  try {
    const props = (await cmd('Runtime.getProperties', { objectId: res.objectId, ownProperties: true }).catch(() => null))?.result ?? [];
    const ids = props.filter((p) => /^\d+$/.test(p.name ?? '') && p.value?.objectId).slice(0, FIELDS_CHECKED).map((p) => p.value.objectId);
    await Promise.all(ids.map(async (objectId) => {
      try {
        const backend = (await cmd('DOM.describeNode', { objectId }).catch(() => null))?.node?.backendNodeId;
        if (Number.isInteger(backend)) out.add(backend);
      } finally {
        await cmd('Runtime.releaseObject', { objectId }).catch(() => undefined);
      }
    }));
  } finally {
    await cmd('Runtime.releaseObject', { objectId: res.objectId }).catch(() => undefined);
  }
  return out;
}

async function cleanHearFrame(frameId) {
  const params = frameId ? { frameId } : undefined;
  const nodesOf = (r) => (Array.isArray(r?.nodes) && r.nodes.length > 0 ? r.nodes : null);
  const snap1 = nodesOf(await cmd('Accessibility.getFullAXTree', params).catch(() => null));
  if (!snap1) return null;
  const tab = walk;
  if (tab && !frameId) {
    const root = snap1[0]?.backendDOMNodeId;
    if (Number.isInteger(root) && root !== tab.secretDocRoot) {
      tab.secretDocRoot = root;
      tab.secretFields = new Set();
      tab.secretByField = new Map();
    }
  }
  const remembered = tab ? (tab.secretFields ??= new Set()) : new Set();
  const marked1 = await findMarkedBackends(frameId);
  const fields1 = snap1.filter(isFieldNode);
  if (!fields1.length && !marked1.size) return walkMatcher(tab) ? redactTreeSnapshot(snap1, tab) : snap1;
  const preCheck = new Map();
  if (fields1.length) {
    const byId1 = new Map(snap1.map((n) => [n.nodeId, n]));
    const parentOf1 = parentMapOf(snap1);
    const confirmedTyped1 = new Set();
    await Promise.all(fields1.slice(0, FIELDS_CHECKED).map(async (n) => {
      if (!Number.isInteger(n.backendDOMNodeId)) return;
      const node = await cmd('DOM.describeNode', { backendNodeId: n.backendDOMNodeId }).then((r) => (r?.node?.nodeName ? r.node : null), () => null);
      const ctx = fieldContext(n, byId1, parentOf1);
      const confirmed = Boolean(node && (remembered.has(n.backendDOMNodeId) || secretField(node, ctx.name, ctx.desc, ctx.textLike, ctx.group)));
      if (confirmed && String(node.nodeName).toUpperCase() !== 'SELECT' && ctx.textLike) confirmedTyped1.add(n.nodeId);
      preCheck.set(n.backendDOMNodeId, {
        secret: !node || confirmed,
        confirmed,
        sig: node ? fieldSignature(node) : '',
      });
    }));
    if (confirmedTyped1.size) learnConfirmedSecrets(snap1, byId1, parentOf1, confirmedTyped1, tab);
  }
  const snap2 = nodesOf(await cmd('Accessibility.getFullAXTree', params).catch(() => null));
  if (!snap2) return null;
  const marked2 = await findMarkedBackends(frameId);
  return withoutSecrets(snap2, { preCheck, markedIds: new Set([...marked1, ...marked2, ...remembered]), confirmedSecrets: remembered });
}

/**
 * The walked tab's accessibility tree, as a screen reader starts from it: the top document's, and each frame's of the
 * same site by its frame element (another site's is listed as null, never read), with each secret field by its role only.
 */
async function hearTree() {
  if (walk?.secretStoreFull) return { nodes: [], frames: [], unavailable: true };
  const { frameTree } = await cmd('Page.getFrameTree');
  const urls = new Map();
  const list = (t) => { urls.set(t.frame.id, t.frame.url); for (const c of t.childFrames ?? []) list(c); };
  list(frameTree);
  const home = webOrigin(frameTree.frame.url);
  const ours = (url) => typeof url === 'string' && (url === 'about:blank' || url === 'about:srcdoc' || (home !== null && webOrigin(url) === home));
  // Frames are found in the tree once it is without secrets: a frame inside a secret field goes with the field.
  let nodes = await cleanHearFrame();
  if (!nodes) return { nodes: [], frames: [], unavailable: true };
  const genBeforeFrames = walk?.secretGen ?? 0;
  const frames = [];
  const queue = nodes.filter((n) => !n.secret && isFrameNode(n));
  while (queue.length && frames.length < FRAMES_MAX) {
    const el = queue.shift().backendDOMNodeId;
    const frameId = (await cmd('DOM.describeNode', { backendNodeId: el }).catch(() => null))?.node?.frameId;
    const inner = frameId && ours(urls.get(frameId)) ? await cleanHearFrame(frameId) : null;
    frames.push([el, inner]);
    for (const n of inner ?? []) if (!n.secret && isFrameNode(n)) queue.push(n);
  }
  // A secret learned in a same-origin child frame may also be echoed in the top document or an earlier sibling frame.
  if ((walk?.secretGen ?? 0) !== genBeforeFrames) {
    nodes = redactTreeSnapshot(nodes, walk);
    for (const pair of frames) if (pair[1]) pair[1] = redactTreeSnapshot(pair[1], walk);
  }
  if (walk?.secretStoreFull) return { nodes: [], frames: [], unavailable: true };
  return { nodes, frames };
}

/** The top document's element that has focus, by number (a frame, where focus is inside one), or null. Read in the walk's own reading world. */
async function focusedNode() {
  const tab = walk;
  const contextId = await readerWorld(tab);
  const { result } = await cmd('Runtime.evaluate', { expression: 'document.activeElement', contextId }).catch(() => ({}));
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
  // A frame's own body only where it is the field, as a rich-text editor's is.
  let el = document.activeElement;
  for (;;) {
    if (el && el.shadowRoot && el.shadowRoot.activeElement) { el = el.shadowRoot.activeElement; continue; }
    const tag = String(el?.localName ?? '').toLowerCase();
    if (['iframe', 'frame', 'object', 'embed'].includes(tag)) { let inner = null; try { inner = el.contentDocument; } catch { inner = null; } if (inner && inner.activeElement && (inner.activeElement !== inner.body || inner.body.isContentEditable === true)) { el = inner.activeElement; continue; } }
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
/**
 * `typeInto` (its `source`, `noSecrets` already set) run in each frame the top document holds and can read, as a key's
 * check reads focus (`look`), in a world of our own there, until one has the field: the keys that follow go where it
 * left focus. Its boxes come back in the top viewport. A frame on another origin, sandboxed, or drawn turned or scaled
 * (as `hitIn` refuses one) is never tried.
 */
async function typeInFrames(source, at) {
  const { frameTree } = await cmd('Page.getFrameTree');
  for (const { frame } of (frameTree.childFrames ?? []).slice(0, FRAMES_MAX)) {
    // Paused or taken over meanwhile: nothing of the person's tab is read or focused.
    if (fences !== at) return null;
    if (sessionOfFrame(frame.id) || (await inLookout('0')) === null) continue;
    const owner = await cmd('DOM.getFrameOwner', { frameId: frame.id }).catch(() => null);
    const element = owner && (await cmd('DOM.resolveNode', { backendNodeId: owner.backendNodeId, executionContextId: walk.lookout.context }).catch(() => null))?.object;
    if (!element?.objectId) continue;
    const readable = await cmd('Runtime.callFunctionOn', { objectId: element.objectId, functionDeclaration: 'function () { try { const w = this.contentDocument && this.contentWindow; return w ? [w.innerWidth, w.innerHeight] : null; } catch { return null; } }', returnByValue: true }).catch(() => null);
    await cmd('Runtime.releaseObject', { objectId: element.objectId }).catch(() => undefined);
    const size = readable?.result?.value;
    const drawn = Array.isArray(size) && (await cmd('DOM.getBoxModel', { backendNodeId: owner.backendNodeId }).catch(() => null))?.model?.content;
    // Upright and its own size, so adding its corner maps its boxes; checked before the helper runs, which types.
    if (!drawn || drawn[1] !== drawn[3] || drawn[5] !== drawn[7] || drawn[0] !== drawn[6] || drawn[2] !== drawn[4] || Math.abs(drawn[2] - drawn[0] - size[0]) > 1 || Math.abs(drawn[5] - drawn[1] - size[1]) > 1) continue;
    const world = await cmd('Page.createIsolatedWorld', { frameId: frame.id, worldName: READER }).catch(() => null);
    if (fences !== at) return null;
    if (!world) continue;
    // Its access checked again in the very script that types: the frame may have gone to another origin since.
    const guarded = `(() => { try { if (!parent.document) return null; } catch { return null; } return ${source}; })()`;
    const { result } = await cmd('Runtime.evaluate', { expression: guarded, contextId: world.executionContextId, returnByValue: true, awaitPromise: true, userGesture: true }).catch(() => ({}));
    if (!result?.value) continue;
    // Read again: the helper scrolls its field into view, which may scroll the top document too.
    const q = (await cmd('DOM.getBoxModel', { backendNodeId: owner.backendNodeId }).catch(() => null))?.model?.content ?? drawn;
    const [dx, dy] = [Math.round(q[0]), Math.round(q[1])];
    const { typed, target, point } = result.value;
    return { value: { typed, target: { ...target, x: target.x + dx, y: target.y + dy }, point: { x: point.x + dx, y: point.y + dy } } };
  }
  return null;
}
async function markTyped(at) {
  const tab = walk;
  // Paused or taken over already: the page is never read while the person holds the tab (Greptile on #1960).
  if (!tab || fences !== at) return undefined;
  const named = await whereFocusIs(`(${fieldName})()`).catch(() => null);
  // Paused while the name was read: nothing is typed there, so nothing is kept (Greptile on this PR).
  if (fences !== at) return undefined;
  if (typeof named?.value === 'string') (tab.typedIn ??= new Set()).add(redactWalkText(named.value, tab));
  return typeof named?.value === 'string' ? redactWalkText(named.value, tab) : named?.value;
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

/**
 * Sends the press or key of op `req` itself: only while it is sent, and only if `req` is the op the person said Yes to
 * (control.js `saidYes`), may its confirm be accepted (`Page.javascriptDialogOpening`). Never while the pointer moves
 * to it or anything is checked, and never for another op sent meanwhile.
 */
async function pressing(req, send) {
  const tab = walk;
  tab.pressing = req;
  try { return await send(); } finally { tab.pressing = null; }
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
    walk = { tabId, name, url: tab.url, origin: site, allowed: [...writable], writable, free: free === true, named: named === true, signInPage: signInPage === true, refused: new Set(), sites: 0, questions: 0, lastInputAt: -Infinity, adopted: true, grouped, mainFrame: undefined, loader: undefined, inflight: new Map(), quietSince: Date.now(), statuses: new Map(), watchers: new Set(), mouse: { x: 0, y: 0, down: false } };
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
  // `goes`: this walk may ask the person to let it visit another site (`mayGo`), where it only looks; an older server
  // never says it, and its walk is refused every other site unasked, as ever.
  // `[AGENT]`: the person's own agent drives (agent.js), not a server: it is asked nothing before a submit (control.js).
  async open(req) {
    const { url, name, allow, helpers: named, signInPage } = req;
    const agent = req[AGENT] === true;
    // A journey the person's agent started (never the person's own agent driving, agent.js): its writes are held
    // whatever the server says.
    const held = strict && !agent;
    const free = held ? false : req.free;
    // The last journey's tab, still being emptied (`emptied`): gone in a moment. Stopped meanwhile, this one never opens.
    if (walk?.emptying && !opening) {
      const waiting = { stopped: false };
      opening = waiting;
      while (walk?.emptying) await sleep(20);
      opening = null;
      if (waiting.stopped) throw fail('Stopped', 'the journey ended before its tab opened');
    }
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
      // `allowed` (where it may go) grows with each Yes; `writable` (where it may change things) never does. One list for
      // the person's own agent, whose sites are both (agent.js `allow`).
      walk = { tabId: tab.id, name, url: 'about:blank', origin: site.origin, allowed: agent ? site.allowed : [...site.allowed], writable: site.allowed, goes: !agent && req.goes === true, refused: new Set(), sites: 0, questions: 0, lastInputAt: -Infinity, free: free === true, agent, strict: held, named: named === true, signInPage: signInPage === true, mainFrame: undefined, loader: undefined, inflight: new Map(), quietSince: Date.now(), statuses: new Map(), watchers: new Set(), mouse: { x: 0, y: 0, down: false }, consoleErrors: [], networkFailures: [], requests: new Map(), contexts: new Map() };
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
      if (sent.errorText) throw fail('Error', `${sent.errorText} at ${redactWalkUrl(String(url))}`);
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
    return { value: redactWalkUrl(walk.url) };
  },

  // In the server's own world (`READER`), made once a document, so what one read leaves (a listener) the next can find.
  async evaluate(req) {
    const tab = walk;
    if (!tab) throw fail('OutingClosed', 'no tab is open');
    if (tab.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to read the page safely');
    const at = fences;
    const staged = await evaluateOnStage(req, at);
    if (staged) return staged;
    overtaken(at);
    const asked = await serverExpression(req);
    let source;
    const run = (contextId) => {
      source = asked;
      if (looksOnlyHere()) {
        if (req.helper === 'typeInto') throw fail('NotAllowed', 'on another site a journey only looks');
        if (req.helper === 'clickByText' && !req.args?.[1]?.locateOnly) source = expression({ fn: linkOnly, args: req.args ?? [], undef: req.undef });
      }
      return cmd('Runtime.evaluate', { expression: source, returnByValue: true, awaitPromise: true, userGesture: true, ...(contextId === undefined ? {} : { contextId }) });
    };
    // A helper names its world; an older server's code is matched for the consent rules' mark.
    const onPage = req.helper !== undefined ? pageWorld.includes(req.helper) : PAGE_WORLD.test(asked);
    let { result, exceptionDetails } = await (onPage ? run() : inReader(tab, run));
    if (exceptionDetails) throw fail('Error', redactWalkText(String(exceptionDetails.exception?.description ?? exceptionDetails.text)).slice(0, 500));
    if (source !== asked && result.value === false) throw fail('NotAllowed', 'on another site a journey only looks');
    // No field in the top document: the same helper in its frames, where a rich-text editor keeps its own.
    if (req.helper === 'typeInto' && result.value == null && fences === at) result = (await typeInFrames(source, at)) ?? result;
    // The page helper that fills a field leaves it focused: its name is kept for the end, as typing's is (Greptile on #1960).
    // A field it refused (`{ blocked: 'secret' }`) was never filled.
    if (req.helper === 'typeInto' && typeof result.value?.typed === 'string') await markTyped(at);
    if (tab.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to read the page safely');
    return result.unserializableValue ? { unserializable: redactWalkText(String(result.unserializableValue)) } : { value: redactWalkData(result.value) };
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
      if (walk?.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to picture the page safely');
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
      if (walk.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to read the page safely');
      const measured = await looks.align(tabId).catch(() => null);
      if (!measured?.ok) throw fail('Error', UNMEASURED);
      return { value: redactWalkData(measured.measurement, walk, 0, { keys: false, numbers: false }) };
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
  async mouse(req) {
    const { action, x, y, dx, dy } = req;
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
      // Puts the pointer at a point, checked. What a press began on keeps it until it is let go, as Chrome itself has it,
      // while that is still the stage: the press is let go and nothing more sent once it has gone, or is on another site.
      const aim = async (px, py) => {
        const held = m.down ? m.on : null;
        let on = m.down ? null : await stageUnder(px, py);
        const node = await onOwnSite(px, py);
        if (held) {
          const now = await stageNow();
          if (now?.session !== held.session || now.origin !== held.origin) {
            await releaseMouse();
            throw fail('NotAllowed', 'what the press began on is gone');
          }
          on = now;
        }
        overtaken(at);
        [m.x, m.y, m.on] = [px, py, on];
        return node;
      };
      const hand = (event) => (m.on?.to ?? cmd)('Input.dispatchMouseEvent', { ...event, ...pointOf(m) });
      // A wheel turned where the pointer is: the page scrolls as it would for a person.
      if (action === 'wheel') {
        const [wx, wy] = Number.isFinite(x) && Number.isFinite(y) ? [x, y] : [m.x, m.y];
        await aim(wx, wy);
        await hand({ type: 'mouseWheel', deltaX: Number(dx) || 0, deltaY: Number(dy) || 0 });
        return {};
      }
      let aimed;
      if (action === 'move' || action === 'click') {
        aimed = await aim(x, y);
        await hand({ type: 'mouseMoved', button: m.down ? 'left' : 'none', buttons: m.down ? 1 : 0 });
      }
      // A native list is focused, never opened (`focusListAt`).
      if (action === 'click') {
        const stage = await stageNow();
        const there = stage !== null && (await pointOnStage(stage, x, y));
        const listed = there ? await onStage(stage, `(${focusListAt})(${Number(x) - stage.x}, ${Number(y) - stage.y})`) : await inLookout(`(${focusListAt})(${Number(x)}, ${Number(y)})`);
        if (listed?.value === true) return {};
      }
      if (action === 'down' || action === 'click') {
        // Checked again just before the press: what the page moved under the pointer since is not pressed. Chrome gives no
        // way to check and press as one, so the network boundary is what holds a frame that slips in between (net-hold.js).
        const under = await aim(m.x, m.y);
        if (aimed !== undefined && under !== aimed) throw fail('NotAllowed', 'what was under the pointer changed');
        overtaken(at);
        m.down = true;
        walk.lastInputAt = Date.now();
        await pressing(req, () => hand({ type: 'mousePressed', button: 'left', buttons: 1, clickCount: 1 }));
      }
      if (action === 'up' || action === 'click') {
        if (action === 'up') {
          try {
            await aim(m.x, m.y);
          } catch (err) {
            // Refused where the pointer is now (or paused meanwhile): the press is cancelled, never finished, so no drag is
            // left held down and nothing is clicked. Measured on Chrome for Testing 158: a release with no button fires
            // neither mouseup nor click, and the next move holds no button (Greptile on #1932).
            if (m.down) {
              m.down = false;
              await hand({ type: 'mouseReleased', button: 'none', buttons: 0, clickCount: 0 }).catch(() => undefined);
            }
            throw err;
          }
        }
        // A button pressed is let go of whatever came meanwhile: a pause never leaves it held down.
        m.down = false;
        await pressing(req, () => hand({ type: 'mouseReleased', button: 'left', buttons: 0, clickCount: 1 }));
      }
      return {};
    });
  },

  // Every key is checked first: none reaches a password, card or one-time-code field, or a frame on another origin, but
  // Tab, Shift+Tab and Escape, which only leave it.
  async keyboard(req) {
    const { action, key, text } = req;
    const at = fences;
    walk.lastInputAt = Date.now();
    if (action === 'press') {
      await typable(String(key));
      if (looksOnlyHere() && !MOVES.has(String(key))) {
        const writes = EDITS.has(String(key)) || (!KEYS[key] && [...String(key)].length === 1);
        // Read in the page, and unread counts as a field: nothing is changed on a site the walk only looks at.
        if (writes || (await whereFocusIs(`(${inField})()`))?.value !== false) throw fail('NotAllowed', 'on another site a journey only looks');
      }
      // Any key that puts text in (Space, Enter, one character however many code units) or takes it out (Greptile on #1960).
      if (EDITS.has(String(key)) || (() => { try { return Boolean(keyOf(String(key)).text); } catch { return false; } })()) await markTyped(at);
      // Paused or taken over while the field's name was read: the key goes nowhere (Greptile on this PR).
      overtaken(at);
      // On a focused native list, its choice steps (`stepList`); on another site, where the walk only looks, it stays.
      const listed = await whereFocusIs(`(${stepList})(${JSON.stringify(String(key))}, ${!lookOnly()})`);
      if (listed?.value !== true) await pressing(req, () => press(key));
    } else {
      let first;
      for (const [i, ch] of [...text].entries()) {
        if (lookOnly()) throw fail('NotAllowed', 'on another site a journey only looks');
        await typable();
        if (i === 0) first = await markTyped(at);
        overtaken(at);
        if (ch === '\n' || ch === '\r') await pressing(req, () => press('Enter'));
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
    return { value: redactWalkData(result.value, walk, 0, { keys: false, numbers: false }) };
  },

  // Fixed reads at a point, in the walk's own world: the element's computed styles, or its ink edges (inspect.js).
  async inspect({ what, x, y }) {
    if (walk?.secretStoreFull) throw fail('NotAllowed', 'too many secrets in this walk to read the page safely');
    const read = INSPECTS[what];
    if (!read) throw fail('NotSupported', `inspect has no ${String(what).slice(0, 40)}`);
    if (!Number.isFinite(x) || !Number.isFinite(y)) throw fail('Error', 'inspect needs a point');
    return { value: redactWalkData((await inLookout(`(${read})(${x}, ${y})`))?.value ?? null, walk, 0, { keys: false, numbers: false }) };
  },

  async waitForNetworkIdle({ idleTime, timeout }) {
    await idle(idleTime, timeout);
    return {};
  },

  // A screen reader's reads, on this tab only and by number: never a protocol method or code from the server.
  async hear({ what, node }) {
    if (what === 'tree') return { value: await hearTree() };
    if (what === 'focused') return { value: await focusedNode() };
    if (what === 'viewport') {
      const { cssVisualViewport: vis, cssLayoutViewport: lay } = await cmd('Page.getLayoutMetrics');
      const width = vis?.clientWidth || lay?.clientWidth || 0;
      const height = vis?.clientHeight || lay?.clientHeight || 0;
      return { value: width > 0 && height > 0 ? { width, height } : null };
    }
    if (what === 'console' || what === 'network') {
      if (walk?.agent !== true) throw fail('NotSupported', `${what} is the person’s own agent’s`);
      if (await passwordIn()) throw fail('Paused', 'not read while a password is in a field');
      const list = what === 'console' ? walk.consoleErrors : walk.networkFailures;
      return {
        value: list.map(({ page: _page, ...entry }) => ({
          ...entry,
          ...(typeof entry.message === 'string' ? { message: redactWalkText(entry.message) } : {}),
          ...(typeof entry.url === 'string' ? { url: redactWalkUrl(entry.url) } : {}),
          ...(typeof entry.statusText === 'string' ? { statusText: redactWalkText(entry.statusText) } : {}),
          ...(typeof entry.error === 'string' ? { error: redactWalkText(entry.error) } : {}),
        })),
      };
    }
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

  // The debugger leaves; the tab stays as the walk left it, unless the walk opened it for itself (`ownsTab`).
  async close() {
    stopOpening();
    const tab = walk;
    const goes = tab ? ownsTab(tab) : false;
    if (tab) rememberTyped(tab);
    if (tab) tab.ending = true;
    if (tab) for (const hook of hooks.closing) await farewell((async () => hook(tab))());
    if (tab && emptied(tab, 'closed', goes)) {
      await tab.emptying;
      if (walk !== tab) return { writes: writesOf(tab) };
    }
    walk = null;
    clearWalkSecrets(tab);
    if (tab) {
      await farewell(Promise.all([releaseMouse(tab), unsize(tab), unhook(tab)]));
      await chrome.debugger.detach({ tabId: tab.tabId }).catch(() => undefined);
      await letGo(tab, 'closed', goes);
    }
    return tab ? { writes: writesOf(tab) } : {};
  },
};
/** The screenshot op as defined here, before control.js wraps every op: `measure` is already behind the barrier. */
const screenshotOnce = ops.screenshot;

// No op names where it acts: the walked tab, and nowhere else (guard.js).
for (const [name, run] of Object.entries(ops)) ops[name] = (req = {}) => { onlyThisTab(req); return run(req); };

