// Who is driving the walked tab: the walk, nobody (paused), or the person (taken over). The person says so from the
// side panel; Stop, and Continue on a pause, also from the badge. Every op the socket asks passes through here first, so the server's engine
// needs to know nothing of it: a paused op simply takes longer, and one refused says why by name
// (the walk protocol, panel control).
import { unseen, whenPressed, withoutBadge } from './badge.js';
import { resultLink } from './handoff.js';
import { AGENT, askId, asWebp, closeWrites, drivenBy, endWalk, fail, fence, fenced, fresh, guardReady, hold, hooks, isAskId, letPast, letWrite, lookOnly, note, onAsk, onSignIn, ops, passwordIn, personHas, pressedNow, redactWalkReply, redactWalkText, regain, samePage, say, seal, sealed, signInNow, signInStill, stopOpening, submitIn, UNREADABLE, unhold, unnote, walk, writesNow } from './driver.js';
import { current, dispatch, onView, ready } from './store.js';
import { ASK_SHOWN, ON_TAB, detachAction, isLive } from './view.js';

/** Ops the hub may always ask: opening and letting go, a look at the tab, and what it tells the panel. */
const FREE = new Set(['open', 'close', 'tab', 'brief', 'step', 'checks', 'finish']);

/** What the hub tells the panel needs no tab: who is coming may be said before one opens, and how it went after it is let go. */
const TABLESS = new Set(['brief', 'step', 'checks', 'finish']);
export const needsNoTab = (op) => TABLESS.has(op);

/** Ops waiting for a pause to end. */
let held = [];
const release = () => { for (const go of held.splice(0)) go(); };

/** Set by Stop: the server may not open another tab on this hand-off. A new hand-off clears it. */
let stopped = false;
/** Set once a walk starts on a plan the person approved in the side panel: it asks nothing mid-way. A new hand-off clears it. */
let plannedWalk = false;
export function rearm() {
  stopped = false;
  unnote();
  plannedWalk = false;
  // The last walk's results page and walker are not this one's.
  void chrome.storage.session.remove(['walkUrl', 'walker']).catch(() => undefined);
}
export function planned(on) { plannedWalk = on; }

/**
 * Pauses the walk for a reason of its own (a sign-in). From walking, or from a person's pause or take-over: in every
 * case the walk is paused, and the other end told why each time that changes. Synchronous to the pause: nothing the
 * server asks is done after it. The walk's own one still of a sign-in page it reached is the only picture after it,
 * taken as it pauses, before the person has the tab (`stillAtSignIn`).
 */
function pauseFor(why) {
  const was = current();
  if (!dispatch({ type: 'pause', why })) return false;
  // `remote`: this build goes on when the person says where the journey was started that they signed in (`continuesFrom`).
  if (was.state !== 'paused' || was.held !== current().held) say({ event: 'paused', why: current().held, ...(current().held === 'sign-in' && carriedOn ? { remote: true } : {}) });
  // The walk itself reached a sign-in: its page pictured once, before the person has it, for a server that takes it.
  if (why === 'sign-in' && was.state === 'walking' && walk?.signInPage) void stillAtSignIn();
  return true;
}
onSignIn(() => { pauseFor('sign-in'); });

/** The longest message the server rejoins from its pieces: one past it ends the walk. */
const MESSAGE_CHARS = 16 * 1024 * 1024 - 64 * 1024;
/** A still taken as any is (the `screenshot` op, without the badge), for the sign-in page alone: kept before the ops below wrap it. */
const shot = unseen('screenshot', ops.screenshot);
/** The sign-in page the walk paused at, as it was before the person had it: its still, or none where it could not be taken safely. */
async function stillAtSignIn() {
  const on = samePage();
  const taken = await signInStill(() => shot({ format: 'png', plain: true }), () => current().state === 'paused' && current().held === 'sign-in');
  if (taken === undefined) return;
  // Its title with its picture only: a sign-in host still loading, or a 401, leaves the tab on the page before.
  const tab = taken && on() ? await chrome.tabs.get(walk.tabId).catch(() => null) : null;
  // The still as taken, where the persona's sight drew the other: as WebP, as a step's is, for the journey map.
  const plain = taken?.plain && on() ? await asWebp(taken.plain).catch(() => null) : null;
  // After the last read, still the page it paused on as it is told: else the picture and its title may be of the next
  // one, and neither goes.
  const still = taken && on() && !walk?.secretStoreFull ? taken : null;
  const title = typeof tab?.title === 'string' && tab.title ? { title: redactWalkText(tab.title).slice(0, 200) } : {};
  const message = { event: 'sign-in-page' };
  // Each picture only while the message still fits what the server rejoins: past that the walk would end, without
  // them the page is a step all the same.
  if (still && JSON.stringify({ ...message, ...title }).length + still.data.length + 16 < MESSAGE_CHARS) Object.assign(message, title, { still: still.data });
  if (message.still && plain && JSON.stringify(message).length + plain.length + 16 < MESSAGE_CHARS) message.plain = plain;
  if (message.still) dispatch({ type: 'pictured' });
  say(message);
}

/** The ops that take something of the page: none runs on a page the walk could not check. */
const LOOKING = new Set(['screenshot', 'evaluate', 'hear', 'inspect', 'measure']);

/** Returns once the walk may act, and not at a sign-in: whether it had to wait for a pause. Throws while the person has the tab. */
async function clear(name) {
  let waited = false;
  for (;;) {
    const { state } = current();
    // A stopped hand-off; the person's own agent's Stop is agent.js's.
    if (stopped && !walk?.agent) throw fail('Stopped', 'the person stopped this journey');
    if (state === 'takeover') throw fail('TakenOver', 'the person is using the tab');
    // Over (the socket went, the tab closed, it failed): nothing is coming back to wait for.
    if (!ON_TAB.includes(state)) throw fail('OutingClosed', 'no tab is open');
    if (state === 'paused' || current().ask) { waited = true; await new Promise((go) => { held.push(go); }); continue; }
    // Not before the walk is guarded again after a hand-back, a write window's change or a debugger that came back
    // (driver.js `guardReady`), nor before the server's scripts are back on after a sign-in pause or a take-over
    // (driver.js `seal`). Paused again meanwhile, or its scripts still off at a sign-in: the op waits, as for any pause.
    await guardReady();
    await fresh();
    if (current().state !== 'walking' || current().ask) continue;
    const signIn = await signInNow();
    if (signIn === null && LOOKING.has(name)) throw fail('NotAllowed', 'the page could not be read');
    // A password in a field: a script waits for the pause, and runs after Continue once no field is filled.
    if (signIn && (name === 'evaluate' || name === 'hear') && (await passwordIn())) {
      if (!pauseFor('sign-in')) throw fail('Paused', 'a journey runs no script while a password is in a field');
      continue;
    }
    if (!signIn || !pauseFor('sign-in')) return waited;
  }
}

/**
 * THE PAUSE'S ONE BARRIER. An op that a pause comes before or during (it arrived while paused, or was still under way
 * when the pause landed) never answers with what it found, nor with an error that might carry the page. A click or a
 * key is not done after Continue: it was decided on a page the person has since used, so it is refused as `Paused`,
 * and the walk goes on from a fresh look. Anything else (a look, a script, a navigation the guard holds to the site)
 * is asked again once the walk goes on, and answers with what it finds then: the walk protocol has every op that
 * arrives while paused answered after `resumed`, the engine reads the page with scripts, and it opens its first page
 * with a navigation, which a sign-in on that page pauses. Letting go of the film passes through a pause, as `open`,
 * `close` and the panel's ops do.
 */
const ACTS = new Set(['mouse', 'keyboard', 'upload']);
const overtaken = () => fail('Paused', 'the journey was paused before this was done; look again');

/* ------------------------------ asking the person first ------------------------------ */

/** How long a question waits for the person (the server's `OUTING_ASK_MS`). */
const ASK_MS = 5 * 60_000;
/** The question standing, if one is: its answer. */
let answering = null;
/** Where a Yes/No is answered besides the panel and the badge (account/worker.js): `yes`, `no`, or nothing. */
let elsewhere = async () => null;
export function answersFrom(listener) { elsewhere = typeof listener === 'function' ? listener : async () => null; }
/**
 * Where the person says they signed in, besides Continue in the panel (account/worker.js): `(open, seen)` resolves to
 * the `at` of a word not `seen` yet, or null. Each one is a press of Continue: checked as one, and refused while the
 * sign-in still shows, when the next one is waited for.
 */
let carriedOn = null;
export function continuesFrom(listener) { carriedOn = typeof listener === 'function' ? listener : null; }
/** The last word taken, across pauses: one the server still shows from before is not taken twice. */
let carriedAt = null;
let carrying = 0;
/** The time left the server says, while `open()`: the panel counts it down (`deadline`). */
const heard = (open) => (left) => { if (open()) dispatch({ type: 'deadline', until: Date.now() + left }); };
async function carryOnFromElsewhere() {
  const mine = ++carrying;
  const open = () => carrying === mine && current().state === 'paused' && current().held === 'sign-in';
  while (carriedOn && open()) {
    const at = await carriedOn(open, carriedAt, heard(open)).catch(() => null);
    if (!at || !open()) return;
    carriedAt = at;
    await attempt('resume', { remote: true });
  }
}

/**
 * Asks the person, in the side panel and on the badge, and waits: `yes`, `no`, `timeout` when nobody answered in time
 * (not a No: the deed is said as `TimeoutError`, the server's `unanswered`), or `void` when the walk stopped walking
 * first (paused, taken over, ended). Nothing else the walk asks is done meanwhile (`clear`).
 */
function consent(ask) {
  // The time left, made a moment on this clock as it is shown, so the panel counts it down.
  if (!dispatch({ type: 'ask', ask: ask.left ? { ...ask, until: Date.now() + ask.left } : ask })) return Promise.resolve('void');
  const said = new Promise((resolve) => {
    const timer = setTimeout(() => settle('timeout'), ASK_MS);
    answering = (value) => { clearTimeout(timer); resolve(value); };
  });
  // A Yes/No may also be answered where the journey was started (chat or the terminal): whichever answer comes first,
  // as a press in the panel would, and only one given to this question (`q`, account/waiting.js). A site's question is
  // the person's alone.
  const mine = answering;
  const open = () => answering === mine;
  if (ask.kind !== 'site') {
    void Promise.resolve().then(() => elsewhere(ask, open, heard(open))).then((value) => { if ((value === 'yes' || value === 'no') && open()) settle(value); }, () => undefined);
  }
  return said;
}
/** The question is over: answered, or gone with the walking. */
function settle(said) {
  const done = answering;
  if (!done) return;
  answering = null;
  dispatch({ type: 'answer' });
  done(said);
  release();
}
// Another site nobody answered for in time stays shut, as a No to it does (driver.js `mayGo`). Raised here, so its time
// left is this side's own wait until the server says otherwise (`heard`).
onAsk((ask) => consent({ ...ask, left: ASK_MS }).then((said) => (said === 'timeout' ? 'no' : said)));
/**
 * Asks the person whether their own agent may use a site (agent.js): `once`, `always`, `no`, `timeout`, or `void`
 * when the walk ended first. Only the panel's buttons answer it, never the page. `left`: ms until what asks ends.
 */
export const askSite = (host, left) => consent({ kind: 'site', what: host, ...(left ? { left } : {}) });

/** Whether the site question standing is a waiting journey's (`askJourney`), which gives way to any walk. */
let journeyAsking = false;
/**
 * Asks the person, with the same site question, whether a journey their agent (`name`) asked for may start on `origin`
 * (account/waiting.js): `once`, `always`, `no` (Not now, or Stop), `timeout`, `void` when it gave way (`withdrawJourney`),
 * or null when the browser is busy with something else. The question is gone again before it answers, so the journey
 * can be taken on at once. Only the panel's buttons answer it, as `askSite`. `left`: ms until the journey ends if
 * Chrome hasn't begun it, as the server said.
 */
export async function askJourney(origin, name, left) {
  await ready;
  if (journeyAsking || !dispatch({ type: 'agent', name, site: origin })) return null;
  journeyAsking = true;
  let said;
  try {
    said = await askSite(new URL(origin).host, left);
  } finally {
    journeyAsking = false;
  }
  // One that gave way left nothing behind, and what took the browser keeps it. Stop on it is Not now.
  const now = current();
  if (said === 'void' && !(now.state === 'stopped' && now.agent && now.tab === null)) return said;
  dispatch({ type: 'agent-over' });
  return said === 'void' ? 'no' : said;
}
/** Whether the question standing is a waiting journey's: its Stop ends no session of the person's agent (agent.js). */
export const askingJourney = () => journeyAsking;
/** A walk taken on, the person's agent opening a page, or a sign-out: a waiting journey's question gives way, unanswered. */
export function withdrawJourney() {
  if (journeyAsking) dispatch({ type: 'unwait' });
}

/**
 * The question for a submit the server did not mark, cut once, so the panel shows just what the server is told (it keeps
 * a question of one line and at most 300 characters as it is, and words a longer one its own way, which no answer
 * matches): one line, the page's label shortened to what the panel shows. The `item` the server says the persona
 * clicked for ("Delete next to Calathea") follows the label, as the server words its own question, when it says more
 * than the label does; it gives way first when the line runs long.
 */
function submitAsk(label, item) {
  const oneLine = (s) => String(s).replace(/[\s\u0000-\u001f\u007f-\u009f]+/g, ' ').trim();
  const cut = (s, n) => s.slice(0, n).replace(/[\uD800-\uDBFF]$/, '').trimEnd();
  const line = oneLine(label);
  const what = `Submit "${line}"`;
  const aim = typeof item === 'string' ? oneLine(item) : '';
  const room = ASK_SHOWN - what.length - 3;
  if (aim && aim.toLowerCase() !== line.toLowerCase() && room > 1) return `${what} (${aim.length <= room ? aim : `${cut(aim, room - 1)}…`})`;
  if (what.length <= ASK_SHOWN) return what;
  return `Submit "${cut(line, ASK_SHOWN - 11)}…"`;
}

/** Words that only point at an item ("next to", "at the bottom") or say what a press does: they tell no row from another. */
const POINTING = /^(?:a|an|the|this|that|these|those|my|your|its|their|next|to|beside|by|near|for|of|on|in|at|with|from|under|over|above|below|and|or|row|item|entry|line|card|button|link|icon|top|bottom|left|right|first|last|page|form|screen|here|there|called|named|labelled|labeled|click|press|tap|select|choose|approve|reject|decline|deny|submit|save|delete|remove|send|pay|confirm|publish|archive|revoke|withdraw|transfer|cancel|add|buy|order|checkout|book|post|like|follow|subscribe)$/;
const wordsOf = (s) => String(s ?? '').toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean);
/** The words of a delete or a pay, as the server's own question tells them. */
const RISKY = /\b(?:delete|remove|erase|revoke|archive|trash|deactivate|cancel|buy|pay|purchase|check ?out|subscribe|upgrade|donate|transfer|withdraw|order)\b/;
/**
 * The `item` the server says the persona clicked for, held up against the row the press lands in (driver.js `rowAt`):
 * the item when every word that tells it from other rows is in that row; false when none is, on a delete or a pay
 * (another row's Delete, or a row that can't be told; `kind` the server's own mark, if it asked): that press is held,
 * never asked about; else undefined, and the question names only the button. Words of the button's whole `name`
 * (driver.js `buttonAt`) need no row: `said` can leave a long one out.
 */
function itemIn(item, said, row, name, kind) {
  const own = new Set(wordsOf(said));
  const tells = [...new Set(wordsOf(typeof item === 'string' ? item : ''))].filter((w) => w.length > 1 && !own.has(w) && !POINTING.test(w));
  if (tells.length === 0) return undefined;
  const there = new Set(wordsOf(row));
  if (tells.every((w) => there.has(w))) return item;
  const whole = new Set(wordsOf(name));
  const rest = tells.filter((w) => !whole.has(w));
  return rest.length > 0 && !rest.some((w) => there.has(w)) && (RISKY.test(said ?? '') || kind === 'delete' || kind === 'pay') ? false : undefined;
}

/**
 * What a row says by itself as time goes by: a relative time ("3 min ago", "just now") or a count with its noun
 * ("5 likes"). Never a clock time, a date, a bare duration or a bare number, which name an item as often as they tick.
 */
const TICKS = /\b(?:a few|an?|\d+)\s+(?:secs?|seconds?|mins?|minutes?|hrs?|hours?|days?|wks?|weeks?|mos?|months?|yrs?|years?|[smhdwy])\s+ago\b|\b\d+(?:mo|[smhdwy])\s+ago\b|\b(?:just now|moments? ago)\b|\b\d[\d,.]*\s*[km]?\s+(?:likes?|views?|comments?|repl(?:y|ies)|reactions?|shares?|reposts?|votes?|points?|unread|new|notifications?|messages?|followers?|stars?|downloads?|online)\b/gi;
const steady = (row) => String(row ?? '').replace(TICKS, ' ').replace(/\s+/g, ' ').trim();
/**
 * Whether a press read right before a Yes presses it (`pressedNow`) is the one asked about: the same control in the same
 * row. A row that can't be told is held to the very node asked about, as two like buttons in one box swap unseen. A row
 * whose times or counts moved by themselves is the same row only on that very node: another row that differs only
 * there is another item. A button is held to its whole name too, as a short label can stay while its text changes.
 */
function samePress(asked, now) {
  if (now?.said !== asked.said) return false;
  if (steady(now.name) !== steady(asked.name)) return false;
  if (now.row === asked.row) return asked.row !== '' || now.node === asked.node;
  return asked.row !== '' && now.node !== undefined && now.node === asked.node && steady(now.row) === steady(asked.row);
}

/** A click or key the server marked (`ask`: delete, pay or send, and its `q`) is done only once the person says yes to it. */
// `left`: the server's ms until the walk ends if nobody answers, as it sent the ask (none from an older server).
const askOf = (name, req) => (ACTS.has(name) && req?.ask && typeof req.ask === 'object' && req.action !== 'up' && req.action !== 'move' ? { kind: req.ask.kind, what: req.ask.what, ...(isAskId(req.ask.q) ? { q: req.ask.q } : {}), ...(Number.isFinite(req.ask.left) && req.ask.left > 0 ? { left: req.ask.left } : {}) } : null);

for (const [name, run] of Object.entries(ops)) {
  if (FREE.has(name)) continue;
  const acting = unseen(name, run);
  ops[name] = async (req) => {
    if (name === 'cdp' && req?.method === 'Page.stopScreencast') return acting(req);
    // The tab's writes never wait: a close is done whoever drives; an open only while walking, else refused.
    if (name === 'writes') {
      if (req?.open === true && stopped) throw fail('Stopped', 'the person stopped this journey');
      if (req?.open === true && current().state === 'takeover') throw fail('TakenOver', 'the person is using the tab');
      if (req?.open === true && current().state !== 'walking') throw fail('Paused', 'the journey is paused');
      // A journey the person's agent started opens writes on a deed the server approved, as any journey does: the guard
      // keeps them to its sites, frames, popups and workers too, and the origin boundary stays up (REN-3192).
      // Opened only on a guarded tab with nothing being asked (cross-model read): never while the person decides
      // something, the debugger is off, or the guard is still coming back.
      if (req?.open === true && current().ask) throw fail('Paused', 'the person is answering a question');
      if (req?.open === true) {
        // A close that comes while this waits wins: the open never undoes it (Greptile on #1948).
        const shut = writesNow();
        await guardReady();
        if (writesNow() !== shut) throw fail('Paused', 'the writes were closed meanwhile');
        if (stopped) throw fail('Stopped', 'the person stopped this journey');
        if (!walk || walk.lost || current().state !== 'walking') throw fail('Paused', 'the journey is paused');
        // Looked at again after the wait, and never with a sign-in on the page, or one that can't be read (cross-model
        // read): a password goes nowhere through an open write window.
        if (current().ask) throw fail('Paused', 'the person is answering a question');
        if ((await signInNow()) !== false) throw fail('Paused', 'the page asks for a sign-in');
        if (!walk || walk.lost || current().state !== 'walking' || current().ask) throw fail('Paused', 'the journey is paused');
        // Last, right before it opens: nothing waits between this and the open.
        if (writesNow() !== shut) throw fail('Paused', 'the writes were closed meanwhile');
      }
      return acting(req);
    }
    let ask = askOf(name, req);
    let agreed = ask === null;
    let saidYes = false;
    // A free walk holds no write: a submit the server did not mark is asked here first, once the walk may act. The
    // person's own agent is trusted at the agent, as their own hands are (REN-2053): it is asked nothing.
    let checked = ask !== null || !ACTS.has(name) || walk?.agent === true;
    // The click as it was asked about, its control and row: a Yes presses only that (`pressedNow`).
    let askedPress = null;
    for (;;) {
      const at = fenced();
      if (!(await clear(name)) && at === fenced()) {
        if (!checked) {
          checked = true;
          // Looked at as the press will be made, with the badge out of the way: else a submit under it goes unasked.
          const press = await submitIn(name, req, withoutBadge);
          if (press) {
            const item = press.said === UNREADABLE ? undefined : itemIn(req?.item, press.said, press.row, press.name);
            if (item === false) throw fail('NotAllowed', 'can’t match that button to the item; name it as its row shows it');
            // Raised here: its time left is this side's own wait until the server says otherwise (`heard`).
            [ask, agreed] = [{ kind: 'send', what: press.said === UNREADABLE ? 'Press something it can’t read' : submitAsk(press.said, item), q: askId(), left: ASK_MS }, false];
            askedPress = press;
          }
          continue;
        }
        if (!agreed) {
          // Another site the person let the walk go to is only looked at: no deed is asked for there.
          if (lookOnly()) throw fail('NotAllowed', 'on another site a journey only looks');
          // A click or key the server asks about is read as it is asked, as one asked here was, and held the same way
          // when its row shows none of the item it is for: the server's question is never put for another row's Delete.
          if (!askedPress) {
            askedPress = await pressedNow(name, req, withoutBadge);
            if (askedPress && askedPress.said !== UNREADABLE && itemIn(req?.item, askedPress.said, askedPress.row, askedPress.name, ask.kind) === false) throw fail('NotAllowed', 'can’t match that button to the item; name it as its row shows it');
          }
          // The server stops the deed's clock while the person decides: it did not arm this ask, so it is told, with
          // the question as the person sees it, so an answer given where the journey was started matches it.
          if (!askOf(name, req)) say({ event: 'asking', kind: 'send', what: ask.what, q: ask.q });
          const asked = writesNow();
          const said = await consent(ask);
          if (said === 'no') throw fail('Declined', 'the person said no');
          if (said === 'timeout') { dispatch({ type: 'unanswered' }); throw fail('TimeoutError', 'nobody answered in time'); }
          if (said !== 'yes' || at !== fenced()) throw overtaken();
          // The Yes opens the deed's writes until the server closes them or the walk stops walking. Looked at
          // afresh before it is done: a sign-in that showed meanwhile still pauses it, and closes them.
          await letWrite(asked);
          agreed = true;
          saidYes = true;
          continue;
        }
        // Read again right before the press a Yes let through: another control, or the same in a row that changed
        // meanwhile (a list re-sorted, a row gone), is not what the person said Yes to. Held, and its writes close.
        if (saidYes && askedPress) {
          const now = await pressedNow(name, req, withoutBadge);
          if (at !== fenced()) throw overtaken();
          if (!samePress(askedPress, now)) {
            closeWrites();
            throw fail('NotAllowed', 'the row there changed after the Yes; not pressed, look again');
          }
        }
        let out;
        let failed = null;
        // The press the person said Yes to may have its own confirm accepted, only as it is sent (driver.js `pressing`).
        const tab = saidYes ? walk : null;
        if (tab) tab.saidYes = req;
        try { out = await acting(req); } catch (err) { failed = err; } finally { if (tab && tab.saidYes === req) tab.saidYes = null; }
        // A look is checked again once done: a script can wait for a password to be filled, so what it found (or its
        // error) never goes out if a sign-in or a filled field shows now, or the page can't be read.
        if (at === fenced() && LOOKING.has(name)) {
          const signIn = await signInNow();
          if (signIn) pauseFor('sign-in');
          if (signIn !== false) throw overtaken();
        }
        if (at === fenced()) { if (failed) throw failed; return redactWalkReply({ ...req, op: name }, out); }
      }
      // Focus a screen reader moved is a key's: not done on a page the person has used since.
      // So is any op of the person's own agent's: it was told it was paused, and asks again.
      if (ACTS.has(name) || (name === 'hear' && req?.what === 'focus') || walk?.agent) throw overtaken();
    }
  };
}
const open = ops.open;
ops.open = (req) => {
  // The agent's own Stop is agent.js's: a stopped hand-off never blocks it, nor it a hand-off.
  if (stopped && req?.[AGENT] !== true) throw fail('Stopped', 'the person stopped this journey');
  return open(req);
};

/* ------------------------------ what the hub tells the panel ------------------------------ */

ops.brief = async ({ persona, errand }) => { dispatch({ type: 'brief', persona, errand }); return {}; };
ops.step = async ({ step }) => { dispatch({ type: 'step', step }); return {}; };
ops.checks = async ({ met }) => { dispatch({ type: 'checks', met }); return {}; };
/** The person's own tab, while a walk of it has not yet shown its result: the result opens beside it, once. */
let resultBeside = null;
ops.finish = async ({ outcome, failed }) => {
  // On the walk's own server only: its public host or its app host (handoff.js).
  const replayUrl = resultLink(outcome?.replayUrl, (await chrome.storage.session.get('handoff')).handoff?.socket);
  dispatch({ type: 'finish', outcome, replayUrl, failed });
  const beside = resultBeside;
  if (replayUrl && beside !== null) {
    resultBeside = null;
    const tab = await chrome.tabs.get(beside).catch(() => null);
    await chrome.tabs.create({ url: replayUrl, active: true, ...(tab ? { windowId: tab.windowId, index: tab.index + 1, openerTabId: beside } : {}) }).catch(() => undefined);
  }
  return {};
};

/* ------------------------------ what the person says ------------------------------ */

const TOLD = { pause: 'paused', resume: 'resumed', takeover: 'takeover', handback: 'handback' };
/** What gives the walk the tab back, and from where. */
const GOING_ON = { resume: 'paused', handback: 'takeover' };

/** Does what the person asked, if it is on offer right now. Resolves to whether it was. */
export async function command(name) { return (await attempt(name)) === true; }

/**
 * As `command`, resolving to true, or why Continue or Hand back was refused (for the side panel): `sign-in` still
 * shows, a `script` of the server's may still be on, the `tab` can't be got back, or it `closed`. Anything else: false.
 * A refusal is told the other end too, once a walk.
 */
async function attempt(name, { remote = false } = {}) {
  const said = await tryTo(name, remote);
  if (typeof said === 'string') note('continue-refused', said);
  return said;
}
async function tryTo(name, remote = false) {
  if (name === 'yes' || name === 'no' || name === 'once' || name === 'always') {
    // A site's question takes Allow once, Always allow or Not now; any other, Yes or No.
    const site = current().ask?.kind === 'site';
    if (!answering || !(name === 'no' || (site ? name !== 'yes' : name === 'yes'))) return false;
    settle(name);
    return true;
  }
  if (name === 'stop') {
    if (!isLive(current())) return false;
    stopped = true;
    stopOpening();
    dispatch({ type: 'stop' });
    release();
    // The debugger leaves the tab at once, and the server is told who ended it.
    if (walk) await endWalk({ event: 'stopped', by: 'person' }, 'stopped', { tidy: true });
    else say({ event: 'stopped', by: 'person' });
    return true;
  }
  // Going on is checked again: while the debugger cannot get back on the tab (another extension's frame is in it), or
  // a sign-in host or a 401 still shows, the walk stays paused.
  if (GOING_ON[name] === current().state && walk && !(await regain())) return walk ? 'tab' : 'closed';
  // Nor while a script of the server's may still be on the tab (driver.js `seal`): asked off once more on each press.
  if (GOING_ON[name] === current().state && walk && !(await sealed())) return 'script';
  // Continue at a sign-in is the person's word that it is done: a password field still on this page pauses no more.
  // Said where the journey was started (`remote`), nobody saw the page: it goes on only once no sign-in shows at all,
  // a password field still on this page included, and a page it can't read holds it too.
  if (GOING_ON[name] === current().state && current().held === 'sign-in' && !remote) letPast();
  if (GOING_ON[name] === current().state && walk) {
    const shows = await signInNow({ strict: remote });
    if (remote ? shows !== false : shows) { letPast(false); pauseFor('sign-in'); return 'sign-in'; }
  }
  if (GOING_ON[name] === current().state && walk?.lost) return 'tab';
  if (!Object.hasOwn(TOLD, name) || !dispatch({ type: name })) return false;
  say({ event: TOLD[name] });
  release();
  return true;
}

whenPressed((what) => { void command(what); });

// Paused is paused whoever paused it: the walk takes and tells nothing of the page until it goes on (driver.js `hold`).
// A sign-in pause the person then takes over stays that way: they are signing in.
const hushes = (view) => view.state === 'paused' || (view.state === 'takeover' && view.held === 'sign-in');
let walking = false;
let atSignIn = false;
onView((view) => {
  // Before anything else hears of it: every op under way is overtaken from this moment.
  if (walking && view.state !== 'walking') fence();
  walking = view.state === 'walking';
  // Where the person may sign in, nothing the server put in the page is: off before the tab is told anything more.
  if (view.state === 'takeover' || (view.state === 'paused' && view.held === 'sign-in')) seal(view.held === 'sign-in' ? 'sign-in' : 'takeover');
  // Taken over, or a question standing: the film takes nothing of it (the badge shows the question, badge.js `hidden`).
  personHas(view.state === 'takeover' || Boolean(view.ask));
  // Taken over, what the person sends is theirs, not held; paused at a sign-in, what follows their own press or key (driver.js `holding`).
  drivenBy(view.state === 'takeover' ? 'takeover' : view.state === 'paused' && view.held === 'sign-in' ? 'sign-in' : null);
  // A question the walk no longer stands behind is over, unanswered.
  if (answering && !view.ask) settle('void');
  // Paused at a sign-in: the person may say where the journey was started that they are done.
  const signingIn = view.state === 'paused' && view.held === 'sign-in';
  if (signingIn && !atSignIn) void carryOnFromElsewhere();
  atSignIn = signingIn;
  // Only the person's own take-over at a sign-in opens the sign-in pages to the tab: a page can fake a sign-in
  // and so a pause, never a take-over.
  void (hushes(view) ? hold(view.state === 'takeover' && view.held === 'sign-in') : unhold());
});

hooks.opened.push((tab) => {
  // A planned walk's results open from the panel's own button instead.
  resultBeside = tab.adopted && !plannedWalk ? tab.tabId : null;
  dispatch({ type: 'opened', name: tab.name, site: tab.origin, tab: tab.tabId });
});
hooks.closed.push((why, tab) => {
  // Before the end shows: what the persona left typed, so the end can say it (the tab is the person's from here).
  if (tab?.leftTyped?.length) dispatch({ type: 'left', fields: tab.leftTyped, more: tab.leftMaybeMore === true });
  // A tab it opened that stays because the person had it (driver.js `letGo`): the end says it is left for them.
  if (tab?.kept) dispatch({ type: 'kept', by: tab.kept });
  dispatch(why === 'stopped' ? { type: 'stop' } : detachAction(why));
  release();
});
hooks.said.push((message) => {
  if (message.event === 'blocked') dispatch({ type: 'blocked', what: message.what, url: message.url });
});
// A sign-in the person did without a press or key in the tab (a passkey, a phone, another site's frame): the panel says to stop and start again.
hooks.withheld.push(() => { dispatch({ type: 'withheld' }); note('withheld'); });

// Only the side panel controls a walk: not a content script, nor any other page of this extension.
const PANEL = chrome.runtime.getURL('walks/panel/');
chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (typeof message?.control !== 'string') return false;
  if (sender.id !== chrome.runtime.id || sender.origin !== self.location.origin || !sender.url?.startsWith(PANEL)) return false;
  void attempt(message.control).then((said) => respond(typeof said === 'string' ? { ok: false, why: said } : { ok: said }));
  return true;
});
