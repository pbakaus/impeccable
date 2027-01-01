// What a walk looks like from outside it: one plain object the worker keeps, the side panel draws and the badge
// sums up. `reduce` is the whole state machine: it answers the same object back for anything that does not apply,
// which is also how the worker knows a control (Pause, Take over, Stop) was not on offer.
//
// Nothing here touches Chrome, so it runs anywhere: the worker, the panel's stub harness, a spec.

// The states: signed-out, idle, waiting, walking, paused, takeover, done, stopped, failed.
/** A walk is under way: something is waiting to be walked, or being walked. */
export const LIVE = ['waiting', 'walking', 'paused', 'takeover'];
/** The debugger is on the tab. */
export const ON_TAB = ['walking', 'paused', 'takeover'];
/** Why a walk failed, as the panel shows it. */
export const FAILURES = ['tab-closed', 'connection', 'left-site', 'unguarded', 'switched-off', 'unanswered', 'held-too-long', 'walk-paused'];
/** How a journey ended, from the one list the server sends on every door: the end screen and History say it by this. */
export const ENDINGS = ['through', 'friction', 'partway', 'stuck', 'out-of-time', 'said-no', 'stopped', 'not-started', 'failed'];

const STEPS_KEPT = 200;
const NOTES_KEPT = 20;

export const isLive = (view) => LIVE.includes(view.state);

/** Before any walk: whether this browser has ever been handed one decides which empty state it is. */
export function emptyView(linked = false) {
  return { v: 1, state: linked ? 'idle' : 'signed-out', linked, agent: false, who: null, workflow: null, site: null, tab: null, steps: [], notes: [], outcome: null, failure: null, held: null, ask: null, withheld: false, pictured: false, unanswered: false };
}

const fresh = (view) => ({ ...emptyView(view.linked), state: view.state });
const text = (value, max) => (typeof value === 'string' ? value.slice(0, max) : '');
/** The longest question the panel shows. */
export const ASK_SHOWN = 200;

function workflowOf(errand) {
  if (!errand) return null;
  return { name: text(errand.name, 120), goal: text(errand.goal, 2000), doneWhen: (errand.doneWhen ?? []).slice(0, 6).map((line) => ({ text: text(line, 300), met: false })) };
}

function whoOf(persona, before) {
  const name = text(persona?.name, 120) || before?.name || '';
  // The face the server sent (`brief`), kept while the name stays the same.
  const face = faceOf(persona?.face) ?? (before?.name === name ? before?.face : null);
  return { name, role: text(persona?.role, 200) || before?.role || '', visit: persona?.visit ?? before?.visit ?? null, device: persona?.device ?? before?.device ?? 'desktop', ...(face ? { face } : {}) };
}

/** A persona's face as the panel paints it: a `data:` picture of its face sheet, small enough to keep; else null. */
const FACE = /^data:image\/(?:jpeg|png|webp);base64,[A-Za-z0-9+/]+={0,2}$/;
export const faceOf = (face) => (typeof face === 'string' && face.length <= 360_000 && FACE.test(face) ? face : null);

/**
 * Kinds of question a walk asks the person: a deed the server marked (delete, pay, send), another site (go), or a site
 * the person's own agent wants to use (site: Allow once, Always allow or Not now, agent.js).
 */
const ASKS = ['delete', 'pay', 'send', 'go', 'site'];
/** The faces a step may wear: the cells of a persona's face sheet. */
export const MOODS = ['neutral', 'curious', 'confident', 'confused', 'frustrated', 'delighted'];

const atSignIn = (view) => view.state === 'paused' && view.held === 'sign-in';

/**
 * A finished walk's issues, and apart from them why it ended partway (`stop`): the server's `outcome.stop`, or one it marks
 * `stop`, or else a first issue of an unfinished walk saying the persona left or ran out of time. The reason is never
 * counted, so the panel counts the list the terminal counts.
 */
function issuesApart(outcome) {
  const issue = (one) => ({ step: Number(one.step) || 0, page: text(one.page, 200), what: text(one.what, 400), said: text(one.said, 400) });
  const all = (Array.isArray(outcome.issues) ? outcome.issues : []).slice(0, 50);
  if (outcome.stop && typeof outcome.stop === 'object') return { issues: all.map(issue), stop: issue(outcome.stop) };
  const first = all[0];
  const why = first && (first.stop === true || (outcome.finished !== true && /^(Left: |Ran out of time)/.test(String(first.what ?? ''))));
  return { issues: (why ? all.slice(1) : all).map(issue), stop: why ? issue(first) : null };
}

/**
 * A question stands only while the walk is walking: a pause, a take-over or an end takes it away unanswered. A write
 * held at a sign-in pause (`withheld`), or its page pictured (`pictured`), is told only while that pause lasts.
 */
export function reduce(view, action) {
  const next = step(view, action);
  // An agent's first site is asked before its tab opens, while it waits.
  const standing = next.state === 'walking' || (next.state === 'waiting' && next.ask?.kind === 'site');
  const asked = next.ask && !standing ? { ...next, ask: null } : next;
  // A sign-in's time left goes with it.
  const { heldUntil, ...unheld } = asked;
  const kept = heldUntil !== undefined && !atSignIn(asked) ? unheld : asked;
  return (kept.withheld || kept.pictured) && !atSignIn(kept) ? { ...kept, withheld: false, pictured: false } : kept;
}

function step(view, action) {
  const live = isLive(view);
  const onTab = ON_TAB.includes(view.state);
  switch (action.type) {
    // A walk was handed over: it waits for the server to open its tab.
    case 'handoff':
      if (live) return view;
      return { ...fresh(view), linked: true, state: 'waiting', who: whoOf(action.handoff.persona), workflow: workflowOf(action.handoff.errand), site: action.handoff.site ?? null };
    // The person's own agent asked for the browser (agent.js): it waits for their Allow, then opens its tab.
    case 'agent':
      if (live) return view;
      return { ...fresh(view), linked: view.linked, state: 'waiting', agent: true, who: whoOf({ name: action.name }), site: action.site ?? null };
    // The agent's wait ended with no tab (Not now, or it could not open): back to before it.
    case 'unwait':
      return view.state === 'waiting' && view.agent ? emptyView(view.linked) : view;
    // The agent's session is over, however it ended: no done screen, nothing left behind (the decider, 18 Nov).
    case 'agent-over':
      return view.agent && !ON_TAB.includes(view.state) ? emptyView(view.linked) : view;
    // The tab is open and the debugger is on it. Once the walk is over, the panel shows its end on that tab alone.
    case 'opened':
      if (onTab) return view;
      return { ...(view.state === 'waiting' ? view : fresh(view)), state: 'walking', who: view.state === 'waiting' && view.who?.name ? view.who : whoOf({ name: action.name }), site: action.site ?? view.site, tab: action.tab ?? null };
    // The server says more about who is walking and what for.
    case 'brief':
      if (!live) return view;
      return { ...view, who: whoOf(action.persona, view.who), workflow: action.errand ? workflowOf(action.errand) : view.workflow };
    case 'step': {
      if (!onTab || typeof action.step?.n !== 'number') return view;
      // `refused`: not done, as the server marks it. `no`, the person said No to it or to one before it; `held`, it needed a Yes it could not ask for.
      const refused = ['no', 'held'].includes(action.step.refused) ? { refused: action.step.refused } : {};
      const mood = MOODS.includes(action.step.mood) ? { mood: action.step.mood } : {};
      const step = { n: action.step.n, did: text(action.step.did, 400), said: text(action.step.said, 600), ...(action.step.issue ? { issue: text(action.step.issue, 400) } : {}), ...(action.step.missed === true ? { missed: true } : {}), ...refused, ...mood };
      return { ...view, steps: [...view.steps.filter((kept) => kept.n !== step.n), step].slice(-STEPS_KEPT) };
    }
    case 'checks':
      if (!onTab || !view.workflow || !Array.isArray(action.met)) return view;
      return { ...view, workflow: { ...view.workflow, doneWhen: view.workflow.doneWhen.map((check, i) => ({ ...check, met: action.met[i] === true })) } };
    // Something the guard stopped: told in the feed where it happened.
    case 'blocked':
      if (!onTab) return view;
      return { ...view, notes: [...view.notes, { after: view.steps.at(-1)?.n ?? 0, what: action.what, url: text(action.url, 300) }].slice(-NOTES_KEPT) };
    // A pause with a reason of the walk's own (`why`, a sign-in) also holds a person's pause or take-over to it.
    case 'pause': {
      const held = action.why ?? null;
      if (view.state === 'walking') return { ...view, state: 'paused', held };
      if (!held || !['paused', 'takeover'].includes(view.state) || (view.state === 'paused' && view.held === held)) return view;
      return { ...view, state: 'paused', held };
    }
    // The walk asks the person before it goes on: one question at a time.
    case 'ask':
      if (!(view.state === 'walking' || (view.state === 'waiting' && action.ask?.kind === 'site')) || view.ask || !ASKS.includes(action.ask?.kind)) return view;
      return { ...view, ask: { kind: action.ask.kind, what: text(action.ask.what, ASK_SHOWN), ...(Number.isFinite(action.ask.until) ? { until: action.ask.until } : {}) } };
    case 'answer': return view.ask ? { ...view, ask: null } : view;
    // When what stands ends if nobody answers, as the server says it again (control.js `heard`): the question's, else the
    // sign-in's. A few seconds either way is the same time left, and draws nothing new.
    case 'deadline': {
      const until = action.until;
      const moved = (was) => !Number.isFinite(was) || Math.abs(was - until) >= 5_000;
      if (!Number.isFinite(until)) return view;
      if (view.ask) return view.ask.kind !== 'site' && moved(view.ask.until) ? { ...view, ask: { ...view.ask, until } } : view;
      return atSignIn(view) && moved(view.heldUntil) ? { ...view, heldUntil: until } : view;
    }
    // Nobody answered a deed's question in time: the server ends the walk ('fail').
    case 'unanswered': return ON_TAB.includes(view.state) ? { ...view, unanswered: true } : view;
    // The tab sent a write the hold kept back while paused at a sign-in (a passkey, an approval on a phone, a sign-in
    // button in another site's frame): said once a pause, so a page that keeps sending changes nothing more.
    case 'withheld': return atSignIn(view) && !view.withheld ? { ...view, withheld: true } : view;
    // The sign-in page was pictured as the walk paused there (control.js `stillAtSignIn`): the pause says so.
    case 'pictured': return atSignIn(view) && !view.pictured ? { ...view, pictured: true } : view;
    case 'resume': return view.state === 'paused' ? { ...view, state: 'walking', held: null } : view;
    case 'takeover': return view.state === 'walking' || view.state === 'paused' ? { ...view, state: 'takeover' } : view;
    case 'handback': return view.state === 'takeover' ? { ...view, state: 'walking', held: null } : view;
    case 'stop': return live ? { ...view, state: 'stopped' } : view;
    // What the persona left typed as the walk ended (driver.js `rememberTyped`): the fields' names, never their text.
    // `more`: it may have typed in others too (focus that moved as it typed, or more than four), so the list isn't whole.
    case 'left': return { ...view, left: Array.isArray(action.fields) ? action.fields.slice(0, 4).map((field) => text(field, 40)) : [], leftMore: action.more === true };
    // The walk's own tab stays open because the person had it: how they came to have it (`takeover` or `sign-in`).
    case 'kept': return action.by === 'takeover' || action.by === 'sign-in' ? { ...view, kept: action.by } : view;
    // The server's word on how it went. It may come before or after the tab is let go.
    case 'finish': {
      if (!live && view.state !== 'done') return view;
      const outcome = action.outcome ?? {};
      const doneWhen = Array.isArray(outcome.doneWhen) ? outcome.doneWhen.slice(0, 6).map((check) => ({ text: text(check.text, 300), met: check.met === true })) : null;
      // Why it ended early, where nothing here could tell (a walk held too long would otherwise end as a dropped connection).
      const failed = FAILURES.includes(action.failed) ? action.failed : null;
      return {
        ...view,
        state: failed ? 'failed' : 'done',
        ...(failed ? { failure: { reason: failed, detail: '' } } : {}),
        workflow: view.workflow && doneWhen ? { ...view.workflow, doneWhen } : view.workflow,
        outcome: {
          finished: outcome.finished === true,
          steps: typeof outcome.steps === 'number' ? outcome.steps : view.steps.length,
          ...issuesApart(outcome),
          replayUrl: typeof action.replayUrl === 'string' ? action.replayUrl : null,
          // The journey's time limit ended it before it got there.
          ...(outcome.outOfTime === true && outcome.finished !== true ? { outOfTime: true } : {}),
          // Nothing the persona tried worked: what happened, and what to do where the server knows.
          ...(typeof outcome.stuck?.why === 'string' ? { stuck: { why: text(outcome.stuck.why, 200), fix: text(outcome.stuck.fix, 400) } } : {}),
          // How it ended, from the one list the server sends on every door.
          ...(ENDINGS.includes(outcome.ending?.outcome) ? { ending: outcome.ending.outcome } : {}),
        },
      };
    }
    // The tab was let go with no word on how it went.
    case 'closed': return onTab ? { ...view, state: 'done' } : view;
    // A walk whose question went unanswered ends there: the socket closing after it is no lost connection.
    case 'fail': return live && FAILURES.includes(action.reason) ? { ...view, state: 'failed', failure: { reason: action.reason === 'connection' && view.unanswered ? 'unanswered' : action.reason, detail: text(action.detail, 200) } } : view;
    default: return view;
  }
}

/** What the debugger's leaving means for the walk: Chrome's Cancel is the person stopping it; a tab that is gone, a failure. */
export function detachAction(reason) {
  if (reason === 'closed') return { type: 'closed' };
  if (reason === 'left-site' || reason === 'unguarded') return { type: 'fail', reason };
  if (reason === 'canceled_by_user') return { type: 'stop' };
  return { type: 'fail', reason: 'tab-closed' };
}
