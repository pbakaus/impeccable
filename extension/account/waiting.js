// The check-in: while signed in with Impeccable Pro, every half minute (a Chrome alarm, which outlives the
// worker), once when the worker starts and once right after sign-in, the server is asked which journeys an agent asked
// for. The asking is the check-in: it is how the server knows Chrome is open. Chrome raises no notification for any of
// them.
//
// Most need no answer in Chrome at all: a journey the person allowed where they started it (chat or the terminal) is
// listed with their `grant`, and starts with no question and no page, in a tab of its own, its pill on the page and Stop
// always there. Always allow there adds its site to their list; Allow once starts that journey alone. So does a journey
// on a site the person always allows (`agentSites`, the list they keep in Options), in a build that may (`auto`). While
// Chrome walks another journey, either waits its turn and starts once Chrome is free.
//
// One with neither (from a service that keeps no grant) is asked about in the side panel, with its own site question
// (Allow once, Always allow, Not now): one journey at a time, asked again at the next check-in while it still waits.
// Allow once opens the journey's page; Not now tells the server, which tells the agent. One the side panel can't ask
// about (no site of its own, or our own app's) is left to its page, where Start still starts it, and to the server's
// own wait. One answered or stopped where it was started leaves the list, and its question goes.
import { isOutingPage } from '../walks/handoff.js';
import { isOwnPage } from '../walks/guard.js';

export const ALARM = 'check-in';
/** Chrome's shortest alarm: a journey waits only minutes for its browser. */
const PERIOD = 0.5;
/**
 * The journeys shown, for the server they came from: `{ server, journeys: { [id]: { page, decline? } } }`, the last
 * few. `page` is for a Start that lands on a worker started again; `decline` marks a Not now the server has yet to hear.
 */
const SHOWN = 'agentJourneys';
const KEEP = 20;
/**
 * The journeys Chrome will begin on its own once it is free (allowed where they were started, or on a site the person
 * always allows), while it walks another: `[{ id, persona, task, until? }]`, `until` when the server said how long it
 * waits for Chrome. The side panel shows each as a row (walks/panel/panel.js `waitingRows`).
 */
export const WAITS = 'chromeWaits';

/** The origin of `url`, if it is a web address. */
const originOf = (url) => {
  try { const at = new URL(url); return /^https?:$/.test(at.protocol) ? at.origin : null; } catch { return null; }
};

/** How often a Yes/No standing on a journey an agent started is asked about where it was started. */
export const ANSWER_EVERY_MS = 2000;
/**
 * The Yes or No the person gave where journey `id` was started (chat or the terminal) to `ask` (`{ kind, what, q }`), the
 * question standing on it in Chrome: asked of the server every `ANSWER_EVERY_MS` while `open()`, and only an answer
 * given to that question, by its `q`. An answer to another question, however alike its words, is passed over. A
 * question with no `q` is answered only in Chrome. `yes` or `no`; null once the question closed (a press in Chrome
 * came first) or the server has no such journey. Each time the server says how long is left, `heard(ms)`.
 */
async function answerElsewhere({ session, id, ask, open, wait, heard }) {
  if (!ask?.q) return null;
  while (open()) {
    await wait(ANSWER_EVERY_MS);
    if (!open()) return null;
    const { ok, gone, answer, left } = await session.answer(id).catch(() => ({ ok: false }));
    if (gone) return null;
    if (left && open()) heard?.(left);
    if (ok && answer?.q === ask.q && open()) return answer.value;
  }
  return null;
}

/**
 * Where a Yes/No standing on the walk is answered besides the panel and the badge (walks/control.js `answersFrom`): the
 * walk's journey, as its kept hand-off names it, however it started (the agent's start, or Start pressed on its page,
 * which the terminal opens), asked of the server in use while the question stands and that server stays in use. A walk
 * that is no journey of this person's is answered 404, and asked no more.
 */
export const answersFor = ({ session, chrome, issuer, wait = (ms) => new Promise((done) => { setTimeout(done, ms); }) }) => async (ask, open, heard) => {
  const at = issuer();
  const { handoff } = await chrome.storage.session.get('handoff').catch(() => ({}));
  if (typeof handoff?.outing !== 'string') return null;
  return answerElsewhere({ session, id: handoff.outing, ask, open: () => open() && issuer() === at, wait, heard });
};

/**
 * The person's word, given where the walk's journey was started (chat or the terminal), that they signed in at the
 * sign-in the walk is paused at (walks/control.js `continuesFrom`): asked every `ANSWER_EVERY_MS` while `open()` and
 * the server in use stays in use, the `at` of the first one that is not `seen`. Null once closed or the journey is gone.
 * It only asks the walk to go on, as Continue in the side panel does: it types nothing and allows no site. Each time the
 * server says how long is left to sign in, `heard(ms)`.
 */
export const continuesFor = ({ session, chrome, issuer, wait = (ms) => new Promise((done) => { setTimeout(done, ms); }) }) => async (open, seen = null, heard = null) => {
  const at = issuer();
  const { handoff } = await chrome.storage.session.get('handoff').catch(() => ({}));
  if (typeof handoff?.outing !== 'string') return null;
  const still = () => open() && issuer() === at;
  while (still()) {
    await wait(ANSWER_EVERY_MS);
    if (!still()) return null;
    const { ok, gone, carryOn, left } = await session.answer(handoff.outing).catch(() => ({ ok: false }));
    if (gone) return null;
    if (left && still()) heard?.(left);
    if (ok && carryOn && carryOn.at !== seen && still()) return carryOn.at;
  }
  return null;
};

/**
 * `issuer()` names the server in use; the shown list is that server's alone. `auto`: `{ busy, sites, allow, start, ask, withdraw }`
 * in a build that starts a journey on its own (else null): whether Chrome walks a journey now, the sites the person
 * always allows, adding one, starting one (`start(journey, still, once)`, `once` a site allowed for that start alone),
 * asking about one's site in the side panel (walks/control.js `askJourney`), and letting that question go.
 */
export function checkIns({ session, chrome, issuer, auto = null }) {
  let queue = Promise.resolve();
  let writes = Promise.resolve();
  /** Whether this worker has checked in: one woken by the alarm has, before its own start's check-in. */
  let ran = false;
  /** Moves on with every `forget`: a check-in still under way from before one shows and keeps nothing. */
  let generation = 0;
  /** How many `forget`s are under way: a check-in then does nothing. */
  let forgetting = 0;
  const shown = async () => {
    const kept = (await chrome.storage.session.get(SHOWN).catch(() => ({})))[SHOWN];
    return kept?.server === issuer() && kept.journeys ? kept.journeys : {};
  };
  /** Changes the shown list one change at a time: `change` gets it and changes it in place. `live`: still worth doing. */
  const edit = (change, live = () => true) => {
    const done = writes.then(async () => {
      if (!live()) return undefined;
      const journeys = await shown();
      const result = change(journeys);
      const kept = Object.fromEntries(Object.entries(journeys).slice(-KEEP));
      await chrome.storage.session.set({ [SHOWN]: { server: issuer(), journeys: kept } });
      return result;
    });
    writes = done.catch(() => undefined);
    return done;
  };
  /**
   * Tells the server No for `id`; until it hears, the next check-in asks again. Marked before it is sent, so a worker
   * ended mid-way still asks again.
   */
  const decline = async (id) => {
    // The server it is for, fixed now: a switch while the marker is written never sends it to another.
    const at = issuer();
    // `declined` stays: one called off is never asked about or started again, whoever called it off.
    await edit((journeys) => { journeys[id] = { ...(journeys[id] ?? {}), decline: true, declined: true }; });
    if (issuer() !== at) return;
    const { ok } = await session.decline(id, at).catch(() => ({ ok: false }));
    if (ok) await edit((journeys) => { if (journeys[id]) journeys[id].decline = false; });
  };
  /**
   * Starts journey `id` (`{ page, url }`) the person said yes to, while `still()`: with `allowing` (Always allow), its
   * site joins their list and it starts with no page; otherwise, or when it can't, its page opens. Never our own app's
   * site: it never joins the person's always-allowed sites (cross-model read).
   */
  const begin = async (id, journey, still, allowing) => {
    const origin = auto && allowing && !isOwnPage(journey.url) ? originOf(journey.url) : null;
    if (origin) {
      await auto.allow(origin);
      if (!still()) return;
      // Chrome walks another journey: unkept, so a later check-in takes it as new, on a site they now always allow.
      if (await busy()) { await edit((journeys) => { delete journeys[id]; }, still); return; }
      const started = await auto.start({ ...journey, id }, still).catch(() => ({ ok: false, why: 'failed' }));
      if (started.why === 'refused') { if (still()) await decline(id); return; }
      if (started.ok || started.why === 'gone' || !still()) return;
    }
    if (isOutingPage(journey.page)) await chrome.tabs.create({ url: journey.page, active: true });
  };
  /**
   * Marks journey `id` answered, once: true for the first answer alone, so two answers
   * moments apart never both start it.
   */
  const answer = (id, still) => edit((journeys) => {
    if (!journeys[id] || journeys[id].answered) return false;
    journeys[id].answered = true;
    return true;
  }, still);
  /**
   * The person's grant for `journey`, given where it was started (chat or the terminal), if the server lists one: only
   * for its own start, and never our own app's site.
   */
  const grantOf = (journey) => {
    const origin = auto && !isOwnPage(journey.url) ? originOf(journey.url) : null;
    return origin && journey.grant?.origin === origin ? journey.grant : null;
  };
  /**
   * Starts `journey` on its grant, once answered (`answer`): Always allow first adds its site to the person's list;
   * once starts this journey alone and keeps nothing. Never its page. Asked for only while
   * Chrome is free (`busy`); one this browser still can't take (a walk taken on meanwhile) is called off, so the agent
   * hears now and not at the end of its wait; one the server didn't
   * answer is tried again at once, then at the next check-in while it is still listed.
   */
  const granted = async (journey, grant, still) => {
    if (asking === journey.id) auto.withdraw();
    if (!still()) return;
    if (grant.allow === 'always') { await auto.allow(grant.origin); if (!still()) return; }
    const once = grant.allow === 'once' ? grant.origin : null;
    let started = await auto.start(journey, still, once).catch(() => ({ ok: false, why: 'failed' }));
    // The server may have handed it over and its answer was lost: then it is listed no more, so it is asked again at
    // once (the server lets this browser ask again until the walk joins).
    if (started.why === 'failed' && still()) started = await auto.start(journey, still, once).catch(() => ({ ok: false, why: 'failed' }));
    if (started.ok || started.why === 'gone' || !still()) return;
    if (started.why === 'failed') await edit((journeys) => { if (journeys[journey.id]) journeys[journey.id].answered = false; }, still);
    else await decline(journey.id);
  };
  /**
   * Whether Chrome walks another journey now: one allowed where it was started, or on a site the person always allows,
   * then waits, still listed, and starts at a later check-in once Chrome is free, never called off for it.
   */
  const busy = async () => Boolean(await auto?.busy?.().catch(() => false));
  /** The journey whose site the side panel is asking about, by id: one at a time. */
  let asking = null;
  /** The last check-in's list, its `live()`, the ids it started and when it was read: what `publish` writes the waiting rows from. */
  let round = null;
  /**
   * Writes the journeys waiting for Chrome (`WAITS`) after a check-in that read the list: only while Chrome walks
   * another, and never one started, answered, called off, tried, or asked about in the side panel. A check-in that
   * read nothing leaves the rows as they were.
   */
  const publish = async () => {
    const was = round;
    round = null;
    if (!was || !was.live()) return;
    const [kept, always, walking] = [await shown(), await auto.sites(), await busy()];
    const rows = walking ? was.journeys.filter((journey) => {
      const one = kept[journey.id];
      const origin = originOf(journey.url);
      return !one?.declined && !one?.answered && !one?.tried && !was.taking.has(journey.id) && journey.id !== asking
        && (grantOf(journey) || (origin && !isOwnPage(journey.url) && always.includes(origin)));
    }).map((journey) => ({ id: journey.id, persona: journey.persona, task: journey.task, ...(journey.left ? { until: was.at + journey.left } : {}) })) : [];
    const done = writes.then(() => {
      if (!was.live()) return undefined;
      return rows.length ? chrome.storage.session.set({ [WAITS]: rows }) : chrome.storage.session.remove(WAITS);
    });
    writes = done.catch(() => undefined);
    await done;
  };
  /** Asks about `journey`'s site in the side panel, without waiting: the check-ins go on meanwhile. */
  const offer = (journey, still) => {
    const { id } = journey;
    asking = id;
    void auto.ask(originOf(journey.url), journey.left).then(async (said) => {
      if (asking === id) asking = null;
      if (!still() || !['once', 'always', 'no'].includes(said)) return;
      // Answered: never asked again. Only the first answer starts it.
      if (!(await answer(id, still)) && said !== 'no') return;
      if (!still()) return;
      if (said === 'no') await decline(id);
      else await begin(id, journey, still, said === 'always');
    }).catch(() => { if (asking === id) asking = null; });
  };

  async function once() {
    // Nothing here could start or ask about one: no check-in, so no agent waits on this browser.
    if (!auto) return;
    // The server asked, and this sign-in: an answer that comes after a sign-out or a switch is the old one's.
    if (forgetting > 0) return;
    const server = issuer();
    const at = generation;
    const live = () => at === generation && server === issuer() && forgetting === 0;
    const journeys = await session.waiting({ auto: Boolean(auto) }).catch(() => null);
    if (!journeys || !live()) return;
    const taking = new Set();
    round = { journeys, live, taking, at: Date.now() };
    // Not nows the server has yet to hear.
    for (const [id, journey] of Object.entries(await shown())) if (journey.decline && live()) await decline(id);
    // Kept before it starts or is asked about: a worker ended between the two never takes it a second time.
    const fresh = await edit((kept) => journeys.filter((journey) => !Object.hasOwn(kept, journey.id)).map((journey) => { kept[journey.id] = { page: journey.page, ...(journey.url ? { url: journey.url } : {}) }; return journey; }), live) ?? [];
    /** Whether this check-in started one: one walk at a time, so any other waits for the next check-in. */
    let begun = false;
    for (const journey of fresh) {
      if (!live()) return;
      // Already allowed where it was started: no question and no press.
      const grant = grantOf(journey);
      if (grant) { if (!begun && !(await busy()) && await answer(journey.id, live)) { begun = true; await granted(journey, grant, live); } continue; }
      const origin = auto ? originOf(journey.url) : null;
      const always = origin ? await auto.sites() : [];
      if (!live()) return;
      if (origin && always.includes(origin)) {
        // Chrome walks another journey: it waits, unkept, so a later check-in takes it as new once Chrome is free.
        if (begun || await busy()) { await edit((journeys) => { delete journeys[journey.id]; }, live); continue; }
        const started = await auto.start(journey, live).catch(() => ({ ok: false, why: 'failed' }));
        if (started.ok) { begun = true; taking.add(journey.id); }
        // Handed over but not walked here: called off, and called off again until the server hears. Only to the server
        // and sign-in it came from: after a switch it is that server's to end, as its wait runs out.
        if (started.why === 'refused' && live()) await decline(journey.id);
        // Otherwise started, no longer waiting (another browser took it, or it ended), or the server didn't answer: then
        // a later check-in tries it once more.
        continue;
      }
      // Not a site they always allow yet: the side panel asks (below), and the server says so to the agent. One it
      // can't ask about waits for Start on its page, or the server's own wait.
      if (origin && auto.ask && !isOwnPage(journey.url) && isOutingPage(journey.page)) void session.askWaiting(journey.id, new URL(origin).host).catch(() => undefined);
    }
    if (!auto || !live()) return;
    let kept = await shown();
    // No longer listed: answered or stopped where it was started, or over. The side panel's question goes.
    const listed = new Set(journeys.map((journey) => journey.id));
    if (asking !== null && !listed.has(asking)) auto.withdraw();
    const unlisted = Object.keys(kept).filter((id) => !listed.has(id) && !kept[id].unlisted);
    if (unlisted.length) await edit((journeys) => { for (const id of unlisted) if (journeys[id]) journeys[id].unlisted = true; }, live);
    // Allowed where it was started since it was taken in: the first such starts now, its question gone.
    const given = journeys.find((journey) => { const one = kept[journey.id]; return one && !one.declined && !one.answered && !fresh.includes(journey) && grantOf(journey); });
    if (given && !begun && !(await busy()) && await answer(given.id, live)) { await granted(given, grantOf(given), live); return; }
    let always = await auto.sites();
    // Shown at an earlier check-in, still waiting and unanswered, on a site always allowed since (an Always allow the
    // person gave their agent, or another journey's): the first such starts now. Tried
    // once; never one the person said Not now to, nor one allowed where it was started, which waits for its grant's start.
    const now = journeys.find((journey) => {
      const one = kept[journey.id];
      return one && !one.declined && !one.answered && !one.tried && !fresh.includes(journey) && !grantOf(journey) && !isOwnPage(journey.url) && always.includes(originOf(journey.url));
    });
    if (now && !begun && !(await busy()) && await edit((journeys) => { if (!journeys[now.id]) return false; journeys[now.id].tried = true; return true; }, live)) {
      const started = await auto.start(now, live).catch(() => ({ ok: false, why: 'failed' }));
      if (started.why === 'refused' && live()) await decline(now.id);
    }
    // The side panel asks about one at a time: the first the server still lists, shown and not answered, on a site not
    // always allowed yet. Asked again at a later check-in when nobody answered, or a worker started again lost it.
    if (!auto.ask || asking !== null || !live()) return;
    [kept, always] = [await shown(), await auto.sites()];
    const next = journeys.find((journey) => {
      const one = kept[journey.id];
      const origin = originOf(journey.url);
      return one && !one.declined && !one.answered && origin && !isOwnPage(journey.url) && !always.includes(origin) && !grantOf(journey) && isOutingPage(journey.page);
    });
    if (next && asking === null && live()) offer(next, live);
  }

  return {
    /** Checks in now, one check-in at a time; for the worker's `start`, only if nothing has yet. */
    checkIn({ start = false } = {}) {
      if (start && ran) return queue;
      ran = true;
      queue = queue.then(once).then(publish).catch(() => undefined);
      return queue;
    },

    /**
     * Keeps the alarm while signed in with Pro (`true`), drops it when signed out or not Pro (`false`), and leaves it as
     * it is when the server's word is unknown (`null`): a server out of reach for a moment does not stop the check-ins.
     */
    async keep(on) {
      if (!chrome.alarms || on === null) return;
      if (!on) { await chrome.alarms.clear(ALARM); return; }
      // Only when missing (or made at another pace): making it again would put the next check-in off every time the worker starts.
      if ((await chrome.alarms.get(ALARM))?.periodInMinutes !== PERIOD) await chrome.alarms.create(ALARM, { periodInMinutes: PERIOD });
    },

    /** Signed out, or another server: its list goes, and the side panel's question with it. */
    async forget(until) {
      generation += 1;
      auto?.withdraw();
      // Its list goes first, and no check-in does anything until the sign-out or switch `until` names has finished: one
      // that starts meanwhile starts nothing under the sign-in that's going.
      forgetting += 1;
      const clearing = (async () => {
        writes = writes.then(() => Promise.all([chrome.storage.session.remove(SHOWN), chrome.storage.session.remove(WAITS)])).catch(() => undefined);
        await writes;
      })();
      void Promise.all([clearing.catch(() => undefined), Promise.resolve(until).catch(() => undefined)]).finally(() => { forgetting -= 1; });
      await clearing;
    },

  };
}
