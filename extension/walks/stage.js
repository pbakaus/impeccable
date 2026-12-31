// The stage: the one frame that is the page a person sees. A site shown inside another site's page (a Claude artifact, a
// builder's preview) fills the window, and the page round it is only its wrapper. The walk looks, presses and types there
// as on the page itself; every other frame of another site stays out of reach (driver.js `frameAt`). This file is what
// can be said without Chrome: which box counts, which page helper runs in it, and how points go in and come back out.

/** The least of the window a stage covers. A payment box, a sign-in, an ad or a chat bubble is never this big; a wrapper's site always is. */
export const STAGE_SHARE = 0.7;

/**
 * Where a frame's content sits in the window, from its box as Chrome draws it (`quad`), when it is a stage: upright and
 * at its own size (`inner`, its layout viewport, less a scrollbar `slack`), so adding its corner maps its points, and
 * covering `STAGE_SHARE` of the window (`view`). Else null.
 */
export function stageBox(quad, inner, view, slack = 20) {
  if (!Array.isArray(quad) || quad.length !== 8 || ![...quad, inner?.width, inner?.height, view?.width, view?.height].every(Number.isFinite)) return null;
  const [x, y, right, , , bottom] = quad;
  if (quad[1] !== quad[3] || quad[5] !== quad[7] || quad[0] !== quad[6] || quad[2] !== quad[4]) return null;
  if (Math.abs(right - x - inner.width) > slack || Math.abs(bottom - y - inner.height) > slack) return null;
  const wide = Math.min(right, view.width) - Math.max(x, 0), high = Math.min(bottom, view.height) - Math.max(y, 0);
  if (wide <= 0 || high <= 0 || wide * high < STAGE_SHARE * view.width * view.height) return null;
  return { x, y };
}

/**
 * Where each page helper runs on a page with a stage. `find`: in the stage, then in the page round it when the stage has
 * none. `stage`: in the stage alone. `both`: in both, read as one. `point`: where the point it is given lands. `focus`:
 * where focus is. `armed`: where `armPress` last ran. One not named here is the page's own (its address, its title, its consent rules), as ever.
 */
const ROUTES = {
  clickByText: 'find', typeInto: 'find', scrollBy: 'find',
  readPageInView: 'stage', skimView: 'stage', agentSight: 'stage',
  pageSignature: 'both', pageLinks: 'both',
  confirmingControl: 'point', fieldReads: 'point', armPress: 'point', readPress: 'armed',
  focusedText: 'focus', focusedControl: 'focus', controlKeyEvidence: 'focus', letGoOfFocus: 'focus', secretFocus: 'focus',
};
export const routeOf = (helper) => (Object.hasOwn(ROUTES, helper) ? ROUTES[helper] : null);

const isPoint = (p) => Number.isFinite(p?.x) && Number.isFinite(p?.y);
const moved = (p, { x, y }, by) => ({ ...p, x: p.x + by * x, y: p.y + by * y });

/** A helper's arguments, their points taken from the window into the stage. */
export const intoStage = (args, stage) => args.map((arg) => (isPoint(arg) ? moved(arg, stage, -1) : arg));

/** A helper's answer, its points taken from the stage out into the window, and its window the page's own. */
export function outOfStage(helper, value, stage) {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) return value;
  const out = { ...value };
  if (helper === 'clickByText' || helper === 'typeInto') {
    for (const key of ['target', 'point', 'seen']) if (isPoint(out[key])) out[key] = moved(out[key], stage, 1);
    if (out.view) out.view = { ...stage.view };
  }
  // A link to the stage's own site is a link within the page, as the server reads one: said by its path.
  if (typeof out.href === 'string' && out.href.startsWith(`${stage.origin}/`)) out.href = out.href.slice(stage.origin.length);
  if (helper === 'readPageInView') {
    out.view = { ...stage.view };
    if (Array.isArray(out.controls)) out.controls = out.controls.map((c) => (isPoint(c) ? moved(c, stage, 1) : c));
  }
  if (helper === 'agentSight') {
    out.view = { ...stage.view };
    if (Array.isArray(out.items)) out.items = out.items.map((item) => (isPoint(item?.box) ? { ...item, box: moved(item.box, stage, 1) } : item));
  }
  return out;
}

/** Whether a `find` helper found nothing in the stage: the page round it is tried then. A pane that can't scroll is nothing. */
export const foundNone = (helper, value) => value === null || value === undefined || (helper === 'scrollBy' && value.max === 0);

/** What a `both` helper says of the two read as one. */
export function together(helper, inside, outside) {
  if (helper === 'pageSignature') return `${inside}/${outside}`;
  return [...new Set([...(inside ?? []), ...(outside ?? [])])].slice(0, 2000);
}
