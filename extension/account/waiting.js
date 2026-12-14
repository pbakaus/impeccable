// The check-in: while signed in with Impeccable Pro, every half minute (a Chrome alarm, which outlives the
// worker), once when the worker starts and once right after sign-in, the server is asked which journeys an agent asked
// for. The asking is the check-in: it is how the server knows Chrome is open. Each new journey is shown once, as a
// Chrome notice with Start and Not now. Start opens the journey's page, and only one of our app's outing pages
// (walks/handoff.js): the hand-off runs from there as it does for any journey. Not now tells the server, which tells
// the agent; so does a journey that can't be shown, so no agent is left waiting on a notice nobody saw.
//
// Started on its own (REN-3189, Paul): in a build that may (`auto`), a journey whose start is a site the person always
// allows (`agentSites`, the list they keep in Options) starts walking with no notice and no press, in a tab of its own,
// its pill on the page and Stop always there. On a site not allowed yet the notice offers "Always allow <site> and
// start": that press allows it, and the next journey there starts on its own. The server hears either way. While
// Chrome walks another journey, one on a site they always allow waits its turn and starts once Chrome is free.
//
// The side panel asks it too, with its own site question (Allow once, Always allow, Not now), for a person whose notices
// are hidden or off: one journey at a time, asked again at the next check-in while it still waits. Always allow is the
// notice's own press; Allow once is its Start, which opens the journey's page; Not now is its Not now.
//
// Or nobody in Chrome need answer at all: a journey the person allowed where they started it (chat or the terminal) is
// listed with their `grant`, and starts with no notice, no question and no page. Always allow there adds its site to
// their list, as the press does; Allow once starts that journey alone. One answered or stopped there leaves the list,
// and its notice and question go.
import { isOutingPage } from '../walks/handoff.js';
import { isOwnPage } from '../walks/guard.js';
import { COPY } from '../walks/panel/copy.js';

export const ALARM = 'check-in';
/** Chrome's shortest alarm: a journey waits only minutes for its browser. */
const PERIOD = 0.5;
const NOTICE = 'journey:';
/**
 * The journeys shown, for the server they came from: `{ server, journeys: { [id]: { page, decline? } } }`, the last
 * few. `page` is for a Start that lands on a worker started again; `decline` marks a Not now the server has yet to hear.
 */
const SHOWN = 'agentJourneys';
const KEEP = 20;

/** The origin of `url`, if it is a web address. */
const originOf = (url) => {
  try { const at = new URL(url); return /^https?:$/.test(at.protocol) ? at.origin : null; } catch { return null; }
};

/** How often a Yes/No standing on a journey an agent started is asked about where it was started. */
export const ANSWER_EVERY_MS = 2000;
/**
 * The Yes or No the person gave where journey `id` was started (chat or the terminal) to `ask` (`{ kind, what }`), the
 * question standing on it in Chrome: asked of the server every `ANSWER_EVERY_MS` while `open()`, and only that exact
 * question's. `yes` or `no`; null once the question closed (a press in Chrome came first) or the server has no such journey.
 */
async function answerElsewhere({ session, id, ask, open, wait }) {
  while (open()) {
    await wait(ANSWER_EVERY_MS);
    if (!open()) return null;
    const { ok, gone, answer } = await session.answer(id).catch(() => ({ ok: false }));
    if (gone) return null;
    if (ok && answer && answer.ask === ask.kind && answer.question === ask.what && open()) return answer.value;
  }
  return null;
}

/**
 * Where a Yes/No standing on the walk is answered besides the panel and the badge (walks/control.js `answersFrom`): the
 * walk's journey, as its kept hand-off names it, however it started (the agent's start, or Start pressed on its page,
 * which the terminal opens), asked of the server in use while the question stands and that server stays in use. A walk
 * that is no journey of this person's is answered 404, and asked no more.
 */
export const answersFor = ({ session, chrome, issuer, wait = (ms) => new Promise((done) => { setTimeout(done, ms); }) }) => async (ask, open) => {
  const at = issuer();
  const { handoff } = await chrome.storage.session.get('handoff').catch(() => ({}));
  if (typeof handoff?.outing !== 'string') return null;
  return answerElsewhere({ session, id: handoff.outing, ask, open: () => open() && issuer() === at, wait });
};

/**
 * The person's word, given where the walk's journey was started (chat or the terminal), that they signed in at the
 * sign-in the walk is paused at (walks/control.js `continuesFrom`): asked every `ANSWER_EVERY_MS` while `open()` and
 * the server in use stays in use, the `at` of the first one that is not `seen`. Null once closed or the journey is gone.
 * It only asks the walk to go on, as Continue in the side panel does: it types nothing and allows no site.
 */
export const continuesFor = ({ session, chrome, issuer, wait = (ms) => new Promise((done) => { setTimeout(done, ms); }) }) => async (open, seen = null) => {
  const at = issuer();
  const { handoff } = await chrome.storage.session.get('handoff').catch(() => ({}));
  if (typeof handoff?.outing !== 'string') return null;
  const still = () => open() && issuer() === at;
  while (still()) {
    await wait(ANSWER_EVERY_MS);
    if (!still()) return null;
    const { ok, gone, carryOn } = await session.answer(handoff.outing).catch(() => ({ ok: false }));
    if (gone) return null;
    if (ok && carryOn && carryOn.at !== seen && still()) return carryOn.at;
  }
  return null;
};

/**
 * `issuer()` names the server in use; the shown list is that server's alone. `auto`: `{ busy, sites, allow, start, ask, withdraw }`
 * in a build that starts a journey on its own (else null): whether Chrome walks a journey now, the sites the person
 * always allows, adding one, starting one (`start(journey, still, once)`, `once` a site allowed for that start alone),
 * asking about one's site in the side panel (walks/control.js `askJourney`), and letting that question go; `forget`
 * (optional): taking a site off the person's list, for one they asked where a journey was started to stop allowing.
 */
export function checkIns({ session, chrome, issuer, auto = null }) {
  let queue = Promise.resolve();
  let writes = Promise.resolve();
  /** Whether this worker has checked in: one woken by the alarm has, before its own start's check-in. */
  let ran = false;
  /** Moves on with every `forget`: a check-in still under way from before one shows and keeps nothing. */
  let generation = 0;
  /** How many `forget`s are under way: a press then does nothing. */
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
   * Marks journey `id` answered, once: true for the first answer alone (the panel's or a notice press), so two answers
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
   * Starts `journey` on its grant, once answered (`answer`): Always allow first adds its site to the person's list, as
   * the notice's press does; once starts this journey alone and keeps nothing. Never its page. Asked for only while
   * Chrome is free (`busy`); one this browser still can't take (a walk taken on meanwhile) is called off, so the agent
   * hears now and not at the end of its wait; one the server didn't
   * answer is tried again at once, then at the next check-in while it is still listed.
   */
  const granted = async (journey, grant, still) => {
    if (asking === journey.id) auto.withdraw();
    await chrome.notifications.clear(`${NOTICE}${journey.id}`).catch(() => undefined);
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
  /** Asks about `journey`'s site in the side panel, without waiting: the check-ins go on meanwhile. */
  const offer = (journey, still) => {
    const { id } = journey;
    asking = id;
    void auto.ask(originOf(journey.url)).then(async (said) => {
      if (asking === id) asking = null;
      if (!still() || !['once', 'always', 'no'].includes(said)) return;
      // Answered: never asked again, and its notice goes. Only the first answer starts it.
      if (!(await answer(id, still)) && said !== 'no') return;
      await chrome.notifications.clear(`${NOTICE}${id}`).catch(() => undefined);
      if (!still()) return;
      if (said === 'no') await decline(id);
      else await begin(id, journey, still, said === 'always');
    }).catch(() => { if (asking === id) asking = null; });
  };

  async function once() {
    // No notice to show (a build without the permission): no check-in, so no agent waits on one.
    if (!chrome.notifications) return;
    // The server asked, and this sign-in: an answer that comes after a sign-out or a switch is the old one's.
    if (forgetting > 0) return;
    const server = issuer();
    const at = generation;
    const live = () => at === generation && server === issuer() && forgetting === 0;
    // A site the person asked elsewhere to stop always allowing is off their list before any journey here starts.
    // Only while this check-in still counts: one overtaken by a sign-out or a switch changes nothing.
    const forgot = auto?.forget ? { forgot: async (origins) => { for (const origin of origins) if (live()) await auto.forget(origin); } } : {};
    const journeys = await session.waiting({ auto: Boolean(auto), ...forgot }).catch(() => null);
    if (!journeys || !live()) return;
    // Not nows the server has yet to hear.
    for (const [id, journey] of Object.entries(await shown())) if (journey.decline && live()) await decline(id);
    // Kept before the notice: a worker ended between the two never shows it a second time.
    const fresh = await edit((kept) => journeys.filter((journey) => !Object.hasOwn(kept, journey.id)).map((journey) => { kept[journey.id] = { page: journey.page, ...(journey.url ? { url: journey.url } : {}) }; return journey; }), live) ?? [];
    /** Whether this check-in started one: one walk at a time, so any other waits for the next check-in. */
    let begun = false;
    for (const journey of fresh) {
      if (!live()) return;
      // Already allowed where it was started: no notice and no press.
      const grant = grantOf(journey);
      if (grant) { if (!begun && !(await busy()) && await answer(journey.id, live)) { begun = true; await granted(journey, grant, live); } continue; }
      const origin = auto ? originOf(journey.url) : null;
      const always = origin ? await auto.sites() : [];
      if (!live()) return;
      if (origin && always.includes(origin)) {
        // Chrome walks another journey: it waits, unkept, so a later check-in takes it as new once Chrome is free.
        if (begun || await busy()) { await edit((journeys) => { delete journeys[journey.id]; }, live); continue; }
        const started = await auto.start(journey, live).catch(() => ({ ok: false, why: 'failed' }));
        if (started.ok) begun = true;
        // Handed over but not walked here: called off, and called off again until the server hears. Only to the server
        // and sign-in it came from: after a switch it is that server's to end, as its wait runs out.
        if (started.why === 'refused') { if (live()) await decline(journey.id); continue; }
        // Started, or no longer waiting (another browser took it, or it ended): nothing to show.
        if (started.ok || started.why === 'gone' || !live()) continue;
      }
      const notice = `${NOTICE}${journey.id}`;
      // Not a site they always allow yet: the press allows it and starts, and the server says so to the agent.
      const allowing = Boolean(origin);
      if (allowing) void session.askWaiting(journey.id, new URL(origin).host).catch(() => undefined);
      const made = isOutingPage(journey.page) && await chrome.notifications.create(notice, {
        type: 'basic', iconUrl: chrome.runtime.getURL('icons/icon-128.png'), requireInteraction: true,
        title: COPY.agent.title, message: COPY.agent.line(journey),
        ...(allowing ? { contextMessage: COPY.agent.allowNote(new URL(origin).host) } : {}),
        buttons: [{ title: allowing ? COPY.agent.allowStart(new URL(origin).host) : COPY.agent.start }, { title: COPY.agent.later }],
      }).then(() => true, () => false);
      // Signed out or switched while it was made: it goes with the rest.
      if (!live()) { if (made) await chrome.notifications.clear(notice).catch(() => undefined); return; }
      if (!made) await decline(journey.id);
    }
    if (!auto || !live()) return;
    let kept = await shown();
    // No longer listed: answered or stopped where it was started, or over. Its notice and the side panel's question go.
    const listed = new Set(journeys.map((journey) => journey.id));
    if (asking !== null && !listed.has(asking)) auto.withdraw();
    const unlisted = Object.keys(kept).filter((id) => !listed.has(id) && !kept[id].unlisted);
    if (unlisted.length && await edit((journeys) => { for (const id of unlisted) if (journeys[id]) journeys[id].unlisted = true; return true; }, live)) {
      await Promise.all(unlisted.map((id) => chrome.notifications.clear(`${NOTICE}${id}`).catch(() => undefined)));
    }
    // Allowed where it was started since it was shown: the first such starts now, its notice and question gone.
    const given = journeys.find((journey) => { const one = kept[journey.id]; return one && !one.declined && !one.answered && !fresh.includes(journey) && grantOf(journey); });
    if (given && !begun && !(await busy()) && await answer(given.id, live)) { await granted(given, grantOf(given), live); return; }
    let always = await auto.sites();
    // Shown at an earlier check-in, still waiting and unanswered, on a site always allowed since (an Always allow the
    // person gave their agent, or another journey's): the first such starts now, as the notice's press starts it. Tried
    // once; never one the person said Not now to, nor one allowed where it was started, which waits for its grant's start.
    const now = journeys.find((journey) => {
      const one = kept[journey.id];
      return one && !one.declined && !one.answered && !one.tried && !fresh.includes(journey) && !grantOf(journey) && !isOwnPage(journey.url) && always.includes(originOf(journey.url));
    });
    if (now && !begun && !(await busy()) && await edit((journeys) => { if (!journeys[now.id]) return false; journeys[now.id].tried = true; return true; }, live)) {
      const started = await auto.start(now, live).catch(() => ({ ok: false, why: 'failed' }));
      if (started.why === 'refused') { if (live()) await decline(now.id); }
      else if (started.ok) await chrome.notifications.clear(`${NOTICE}${now.id}`).catch(() => undefined);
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
      queue = queue.then(once).catch(() => undefined);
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

    /** Signed out, or another server: its notices go, and its list with them. */
    async forget(until) {
      generation += 1;
      auto?.withdraw();
      // Its list goes first, and no press or check-in does anything until the sign-out or switch `until` names has
      // finished (cross-model read): one that starts meanwhile starts nothing under the sign-in that's going.
      forgetting += 1;
      const clearing = (async () => {
        writes = writes.then(() => chrome.storage.session.remove(SHOWN)).catch(() => undefined);
        const open = await Promise.resolve().then(() => chrome.notifications?.getAll()).catch(() => ({}));
        await Promise.all(Object.keys(open ?? {}).filter((notice) => notice.startsWith(NOTICE)).map((notice) => chrome.notifications.clear(notice).catch(() => undefined)));
        await writes;
      })();
      void Promise.all([clearing.catch(() => undefined), Promise.resolve(until).catch(() => undefined)]).finally(() => { forgetting -= 1; });
      await clearing;
    },

    /**
     * A press on a notice of ours: `button` 0 is Start (or Always allow and start), 1 is Not now, and none (the notice
     * itself) opens the journey's page: a look is never a grant.
     */
    async pressed(notice, button) {
      if (typeof notice !== 'string' || !notice.startsWith(NOTICE)) return;
      const id = notice.slice(NOTICE.length);
      // As a check-in's: the sign-in and server the press was made under, held through every await from the press
      // itself, so a sign-out or switch meanwhile does nothing more for it (cross-model read).
      if (forgetting > 0) return;
      const at = generation;
      const server = issuer();
      const still = () => at === generation && server === issuer() && forgetting === 0;
      // The side panel's question gives way to a press that may start a journey, and to any press on its own.
      if (button !== 1 || asking === id) auto?.withdraw();
      await chrome.notifications.clear(notice).catch(() => undefined);
      const journey = (await shown())[id];
      if (!journey || !still()) return;
      // Only the first answer starts it: a Not now is told whenever it comes.
      if (!(await answer(id, still)) && button !== 1) return;
      if (button === 1) { await decline(id); return; }
      // Always allow and start, pressed as such: the site joins the person's list, and the journey starts with no page.
      await begin(id, journey, still, button === 0);
    },
  };
}
