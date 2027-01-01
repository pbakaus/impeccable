// The side panel. Signed in, it is where a walk starts and ends: pick a persona, say what they should try, approve
// their short plan, watch them walk with only Stop to press, then one big button to what they found. A walk under way
// is one object, the walk's view (../view.js), which the worker keeps in chrome.storage.session; the panel decides
// nothing of it. Before a walk (the persona, the task, the plan) is the panel's own. Every word comes from copy.js.
// No framework and no build: this folder loads as it is.
//
//   panel.html?tab=<id>             the live panel, of that tab (toolbar.js)
//   panel.html?stub=<name>          a stand-in state (stub.js), for looking at each one
import { COPY } from './copy.js';
import { PICTURES, READING, playJourneys, showJourneys, POINT, PAIRS, ALIGN_BOX, ALIGN_PAIRS, HEAT_PAIR, HEAT_NONE, OUT, NO_JOURNEYS } from './tiles.js';
import { resultLink } from '../handoff.js';
import { emptyView, isLive, reduce } from '../view.js';
import { BUILD } from '../../shared/build.js';
import { BARS, listen, meter, speechCtor } from './voice.js';
import { isLoopback } from '../guard.js';
import OPTIONS from '../persona-options.js';

const params = new URLSearchParams(location.search);
const sitePrompt = params.get('prompt') === 'site';
if (sitePrompt) document.body?.classList?.add('is-site-prompt');
/** Brief settle window on a focused site-approval popup so a stray keystroke while typing elsewhere can't approve. */
const SITE_PROMPT_SETTLE_MS = 700;
const sitePromptReadyAt = sitePrompt ? Date.now() + SITE_PROMPT_SETTLE_MS : 0;
const app = document.getElementById('app');

let view = emptyView(false);
/** What a control does: asks the worker, or, on a stand-in, walks the same state machine here. */
let act = () => undefined;
/** The account as the popup sees it (account/worker.js `status`): null when there is none to offer, undefined until it answers. */
let account = BUILD.account ? undefined : null;
/** Whether the panel's last sign-in did not finish: said until one does. */
let signInFailed = false;
/** Why the last sign-in failed, as the worker says it: `copy` is a copy no server lets in. */
let signInWhy = null;
/**
 * The tab this panel's window shows, and its address (undefined on a stand-in). A finished walk's result is drawn on
 * its own tab alone; a walk stopped or failed says so wherever the panel is.
 */
let here;
let hereUrl = '';
/** Whether that tab's page is loading: its `complete` is then a load's, not that of a move of its #fragment. */
let pageLoading = false;
/** How many loads have ended there. A check or a drawing that fails with one ending meanwhile was early: it goes once more. */
let pageLoads = 0;
/**
 * Before a walk: the personas, the one picked, the task, and where the person is (`home`, `make`, `planning`, `plan`).
 * `sees`: how the persona sees the page on this journey; Make a persona's description, and who it made.
 */
const pre = { personas: undefined, pick: 0, task: '', screen: 'home', plan: null, note: '', width: 'desktop', sees: 'normal', describe: '', making: false, made: null, signingIn: false, menu: false, connected: false, out: 'home' };
/**
 * "Use a persona from your app", a modal over Make a persona (`modal`): the apps, the one picked (`workspace/repo/app`),
 * whether its dropdown is open, and that app's personas. The home's own are the app's at the tab's address (or the app
 * the person chose for it, chrome.storage.local `appForSite`), else the six defaults; the person's own in both. A local
 * address (`localSite`) always has the six: an app chosen there is for that pick only, never kept.
 */
Object.assign(pre, { apps: undefined, modal: false, app: null, appsOpen: false, appPersonas: undefined });
/** Make a persona's own device and disability (`none`, or one of COPY.make.disabilities). */
Object.assign(pre, { device: 'desktop', disability: 'none' });
/** Each disability's icon. */
const NEEDS = { none: 'person', 'low-vision': 'glasses', blind: 'blind', 'colour-blind': 'palette', motor: 'hand', hearing: 'ear', cognitive: 'steps', dyslexia: 'text' };
/** The widths a journey may run at (driver.js `DEVICES`, desktop the tab as it is); the last one picked is kept (`walkWidth`). */
const WIDTHS = ['desktop', 'tablet', 'phone'];
/** How the persona may see the page (../sight.js), each with its icon; a persona's card names its own (`sees`). */
const SIGHTS = { normal: 'eye', older: 'glasses', 'colour-blind': 'palette' };
const SEES_OF = { 'older-eyes': 'older', 'colour-blind': 'colour-blind' };
/**
 * How common each sight is in the US, as a percentage by the youngest age of each band (the persona's band is the last
 * it reaches), and for all ages (`all`). `below`: only a bound is known.
 */
const COMMON = {
  // Adults who wear glasses or contact lenses, NHIS 2016-17, Table 24 of the CDC Vision & Eye Health Surveillance
  // System's NHIS report (NORC, 2025): https://www.norc.org/content/dam/norc-org/pdfs/NHISDataSummaryReportVEHSS.pdf
  normal: { bands: [[18, 46.2], [40, 70.3], [65, 84.9], [85, 85.8]], all: 64.0 },
  // Cataract, 2010 US prevalence by age, NEI "Cataract Tables" (40 and over only; `all` is everyone over 40):
  // https://web.archive.org/web/20210109114800/https://www.nei.nih.gov/learn-about-eye-health/resources-for-health-educators/eye-health-data-and-statistics/cataract-data-and-statistics/cataract-tables
  // Under 40, NEI gives no figure. Only 0.5% of adults 18-39 have ever been told they had one (NHIS 2016-17, Table 20 of
  // the NORC report above), so it stands as a bound.
  older: { bands: [[18, { below: 1 }], [40, 2.51], [50, 5.22], [55, 9.14], [60, 15.45], [65, 24.73], [70, 36.49], [75, 49.49], [80, 68.3]], all: 17.11 },
};
/**
 * Red-green colour blindness, as 1 in so many: inherited, so the same at every age; among people of Northern European
 * ancestry. MedlinePlus Genetics (NIH): https://medlineplus.gov/genetics/condition/color-vision-deficiency/
 */
const COLOUR_BLIND = { men: 12, women: 200 };
/** The persona's own age, where its card opens with it ("A 24-year-old …"); an adult's only, else null. */
function ageOf(person) {
  for (const text of [person?.role, person?.about]) {
    const age = Number(/^\s*an?\s+(\d{1,3})[- ]year[- ]old\b/i.exec(text ?? '')?.[1]);
    if (age >= 18 && age <= 120) return age;
  }
  return null;
}
/** How common `sees` is, in a line naming the persona where its age is known. */
function common(sees, person) {
  if (sees === 'colour-blind') return COPY.home.common[sees](COLOUR_BLIND.men, COLOUR_BLIND.women);
  const age = ageOf(person);
  const { bands, all } = COMMON[sees];
  const share = age === null ? all : bands.findLast(([from]) => age >= from)[1];
  const words = share.below ? COPY.home.share.fewer(100 / share.below) : share >= 10 ? COPY.home.share.about(Math.round(share / 10), 10) : COPY.home.share.about(1, Math.round(100 / share));
  return COPY.home.common[sees](words, age === null ? null : person.name);
}
/** The screen a persona's card names (`device`), else the width the person last picked (`ownWidth`). */
const SCREEN_OF = { mobile: 'phone', tablet: 'tablet' };
let ownWidth = 'desktop';
/** The persona walking (kept in chrome.storage.session `walker`), for its face; and the walk's results page. */
let walker = null;
let walkUrl = null;
/** A stand-in state (stub.js): nothing is asked of the worker for it. */
let stubbed = false;
/** Set once the person opened a walk's results: the panel goes home. A new walk clears it. */
let ended = false;
/** Talk to type (voice.js): the browser's speech recognition, none where it has none; and the listening under way. */
const Speech = speechCtor();
let voice = null;
/** The screen whose box the listening fills, and each box's words in `pre` and how many it holds. */
let voiceAt = null;
const VOICE_BOXES = { home: ['task', 2000], make: ['describe', 1500] };
/** While listening: the mic's level as bars (voice.js `meter`), newest last, and how to end the stream that reads it. */
let metering = null;
/** A press waiting on the microphone answer, so a second press does nothing. */
let asking = false;

/* ------------------------------ building blocks ------------------------------ */

function el(tag, props = {}, ...children) {
  const made = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === 'class') made.className = value;
    else if (key === 'text') made.textContent = value;
    else if (key.startsWith('on')) made.addEventListener(key.slice(2), value);
    else made.setAttribute(key, value === true ? '' : String(value));
  }
  made.append(...children.flat().filter((child) => child !== null && child !== undefined && child !== false));
  return made;
}

const SVG = 'http://www.w3.org/2000/svg';
const ICONS = {
  mic: ['M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3z', 'M5 11a7 7 0 0 0 14 0M12 18v3'],
  out: ['M14 4h6v6M20 4l-9 9M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4'],
  cursor: ['M5 3l14 7-6 2-2 6z'],
  camera: ['M4 8h3l2-2.5h6L17 8h3v11H4z', 'M8.5 13a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0'],
  warn: ['M12 3.5L2.5 20h19z', 'M12 10v4.5M12 17.2v.1'],
  shield: ['M12 3l8 3v6c0 4.5-3.4 8-8 9-4.6-1-8-4.5-8-9V6z', 'M8.5 12l2.5 2.5 4.5-5'],
  tab: ['M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z', 'M3 9h18'],
  desktop: ['M4 5h16a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V6a1 1 0 0 1 1-1z', 'M9 21h6M12 17v4'],
  tablet: ['M6 3h12a1.5 1.5 0 0 1 1.5 1.5v15A1.5 1.5 0 0 1 18 21H6a1.5 1.5 0 0 1-1.5-1.5v-15A1.5 1.5 0 0 1 6 3z', 'M11 18h2'],
  phone: ['M8 3h8a1.5 1.5 0 0 1 1.5 1.5v15A1.5 1.5 0 0 1 16 21H8a1.5 1.5 0 0 1-1.5-1.5v-15A1.5 1.5 0 0 1 8 3z', 'M11 18h2'],
  eye: ['M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12z', 'M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0'],
  glasses: ['M3 14a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0', 'M14 14a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0', 'M10 14c.6-.8 1.3-1.2 2-1.2s1.4.4 2 1.2', 'M3.2 12.8L5.5 6.5h1.5M20.8 12.8L18.5 6.5H17'],
  palette: ['M12 3a9 9 0 1 0 0 18c1.1 0 1.8-.8 1.8-1.7 0-.5-.2-.9-.5-1.2-.3-.3-.5-.7-.5-1.2 0-.9.8-1.7 1.7-1.7H16a5 5 0 0 0 5-5c0-4-4-7.2-9-7.2z', 'M7.5 11.5v.1M10 7.5v.1M14.5 7.5v.1M17 11v.1'],
  blind: ['M3 3l18 18', 'M10.6 5.1A10 10 0 0 1 12 5c6.4 0 10 7 10 7a17 17 0 0 1-2.6 3.5', 'M6.6 6.6C3.7 8.4 2 12 2 12s3.6 7 10 7c1.9 0 3.6-.6 5-1.5', 'M9.9 9.9a3 3 0 0 0 4.2 4.2'],
  person: ['M12 5.5a1.6 1.6 0 1 0 0-3.2 1.6 1.6 0 0 0 0 3.2z', 'M5 8l7 1.5L19 8', 'M12 9.5V14l-3 7M12 14l3 7'],
  hand: ['M8 13V5.5a1.5 1.5 0 0 1 3 0V11', 'M11 10V4.5a1.5 1.5 0 0 1 3 0V11', 'M14 10.5V6a1.5 1.5 0 0 1 3 0v7.5c0 4-2.5 7-6.5 7-2.6 0-4.3-1.4-5.6-3.6L3.6 13.5a1.5 1.5 0 0 1 2.6-1.5L8 14'],
  ear: ['M7 9a5 5 0 0 1 10 0c0 3-2.5 4-3 6.5-.4 2.2-1.6 4-3.8 4-1.7 0-2.9-1.2-3.2-2.7', 'M10 9a2 2 0 0 1 4 0c0 1.2-1 1.8-1.5 2.6'],
  steps: ['M5 6h3M5 12h3M5 18h3', 'M11 6h8M11 12h8M11 18h8'],
  text: ['M3 19l4.5-13h1L13 19', 'M4.8 14h6.4', 'M15 12.5a2.5 2.5 0 0 1 5 0V19', 'M20 15.5c-3.5 0-5.5.8-5.5 2s1 1.6 2 1.6c2 0 3.5-1.2 3.5-3.1'],
  plus: ['M12 5v14M5 12h14'],
  left: ['M15 5l-7 7 7 7'],
  close: ['M6 6l12 12M18 6L6 18'],
  check: ['M5 12.5l4.5 4.5L19 7.5'],
  down: ['M6 9l6 6 6-6'],
  history: ['M3.5 12a8.5 8.5 0 1 0 2.5-6l-2.5 2.5', 'M3.5 4v4.5H8', 'M12 7.5V12l3 2'],
  cog: ['M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z', 'M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z'],
};
function icon(name) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('class', 'ic');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  for (const d of ICONS[name]) {
    const path = document.createElementNS(SVG, 'path');
    path.setAttribute('d', d);
    svg.append(path);
  }
  return svg;
}

/**
 * A persona's face: one cell of its face sheet (six moods, three across and two down), cropped as the app crops it
 * in its own pages: tight under 60px, head and shoulders above. No picture: the initial in the same circle.
 */
const CELLS = ['neutral', 'curious', 'confident', 'confused', 'frustrated', 'delighted'];
function face(person, size, mood = 'neutral', cls = '') {
  const i = Math.max(0, CELLS.indexOf(mood));
  const loose = size >= 60;
  const cx = ((i % 3) + 0.5) / 3;
  const cy = (Math.floor(i / 3) + (loose ? 0.45 : 0.4)) / 2;
  const picture = person?.face ? `--face:url("${person.face.replace(/["\\]/g, '')}");--face-cx:${cx.toFixed(4)};--face-cy:${cy.toFixed(4)};--face-zoom:${(loose ? 3 : 2 / 0.55).toFixed(3)};` : '';
  // `data-face`: a persona still waiting for its photo, one of the person's own or a default (`waitForFaces`), which swaps it in here.
  return el('span', { class: `face ${cls}`.trim(), 'aria-hidden': true, 'data-mood': mood, 'data-face': waitsForFace(person) ? person.slug : undefined, style: `width:${size}px;height:${size}px;${picture}` },
    person?.face ? null : el('span', { class: 'face-letter', text: (person?.name?.trim()[0] ?? '').toUpperCase() }));
}

/**
 * A journey an AI agent runs as a persona (REN-2685, Paul's pick over REN-2450's robot; Loop answer 01a235b8): the
 * persona's own face, with a small robot at its bottom-right corner whose eyes say the agent's state. The web's
 * AgentFace and Robot (frontend/src/lib/ui), drawn the same: the badge 42% of the face (14px at least), a 2px ring.
 * Its eyes: round while it looks, flat once it is sure, a smile when it is done; their color is its mood. The person's
 * own agent sends no mood, so its eyes follow what it is doing: round while it waits for the person's Allow, flat while
 * it drives the page.
 */
const SURE = new Set(['matched', 'opening', 'confident']);
const FOUND = new Set(['done', 'relieved', 'delighted']);
// Kinpaku's own: patina while it looks around, gold when it goes well, deep gold when it's unsure, vermilion when it's stuck.
const EYE = { curious: 'oklch(70% .12 188)', confident: 'var(--gold)', delighted: 'var(--gold)', confused: 'var(--gold-deep)', frustrated: 'var(--vermilion)' };
function robot(state, size, tone = state) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('viewBox', '0 0 84 84');
  const add = (tag, attrs) => { const n = document.createElementNS(SVG, tag); for (const [k, v] of Object.entries(attrs)) n.setAttribute(k, String(v)); svg.append(n); return n; };
  add('rect', { width: 84, height: 84, fill: 'oklch(30% 0 0)' });
  add('rect', { x: 24, y: 68, width: 36, height: 20, rx: 9, fill: 'oklch(66% 0 0)' });
  add('line', { x1: 42, y1: 13, x2: 42, y2: 23, stroke: 'oklch(84% 0 0)', 'stroke-width': 2.5 });
  add('circle', { cx: 42, cy: 11, r: 3.6, fill: 'var(--eye)' });
  add('rect', { x: 12.5, y: 37, width: 6, height: 13, rx: 2.5, fill: 'oklch(66% 0 0)' });
  add('rect', { x: 65.5, y: 37, width: 6, height: 13, rx: 2.5, fill: 'oklch(66% 0 0)' });
  add('rect', { x: 17, y: 22, width: 50, height: 42, rx: 13, fill: 'oklch(84% 0 0)' });
  add('rect', { x: 23, y: 30, width: 38, height: 22, rx: 9, fill: 'oklch(20% 0 0)' });
  const eyes = FOUND.has(state) ? 'found' : SURE.has(state) ? 'sure' : 'looking';
  if (eyes === 'found') add('path', { d: 'M29.8 42q4.2-5.9 8.4 0M44.8 42q4.2-5.9 8.4 0', stroke: 'var(--eye)', 'stroke-width': 2.6, 'stroke-linecap': 'round', fill: 'none' });
  else if (eyes === 'sure') { add('rect', { x: 29.8, y: 39.5, width: 8.4, height: 3.4, rx: 1.7, fill: 'var(--eye)' }); add('rect', { x: 44.8, y: 39.5, width: 8.4, height: 3.4, rx: 1.7, fill: 'var(--eye)' }); }
  else { add('circle', { cx: 34, cy: 41, r: 4.2, fill: 'var(--eye)' }); add('circle', { cx: 50.2, cy: 41, r: 4.2, fill: 'var(--eye)' }); }
  add('rect', { x: 36, y: 56.5, width: 12, height: 2.6, rx: 1.3, fill: 'oklch(66% 0 0)' });
  return el('span', { class: 'robot', 'aria-hidden': true, 'data-eyes': eyes, style: `width:${size}px;height:${size}px;--eye:${EYE[tone] ?? 'var(--mute-deep)'}` }, svg);
}
function agentFace(person, size) {
  const waits = view.state === 'waiting' || Boolean(view.ask);
  return el('span', { class: 'agent-face', style: `width:${size}px;height:${size}px` }, face(person, size),
    robot(waits ? 'looking' : 'opening', Math.max(14, Math.round(size * 0.42)), waits ? 'curious' : 'confident'));
}

const hostOf = (url) => { try { return /^https?:/.test(url) ? new URL(url).host : ''; } catch { return ''; } };
const siteOf = (url) => { try { return /^https?:/.test(url) ? new URL(url).origin : ''; } catch { return ''; } };
const name = () => view.who?.name || walker?.name || '';
/** The persona walking, with its face: the one picked here, else the one the server sent (a walk started elsewhere). */
const walking = () => (walker && walker.name === view.who?.name ? walker : { name: name(), face: view.who?.face ?? null });

/**
 * The site the panel walks; before a walk, History and the cog beside it, which opens the account (`accountMenu`) under it.
 * A screen with a way `back` has the chevron before the site, and the cog where the home has it. `none` is what it says
 * with no site; `more` goes before the cog.
 */
function top(url = hereUrl, { tools = false, back = null, act: named = 'back', none = COPY.top.noSite, more = null } = {}) {
  const host = hostOf(url);
  return el('div', { class: 'top' },
    back ? el('button', { class: 'btn btn-sec sm icon-only', type: 'button', 'data-act': named, title: COPY.top.back, 'aria-label': COPY.top.back, onclick: () => { pre.menu = false; back(); } }, icon('left')) : null,
    host ? el('span', { class: 'where' }, COPY.top.walking, ' ', el('b', { text: host })) : none ? el('span', { class: 'where', text: none }) : null,
    el('span', { class: 'grow' }),
    tools ? el('button', { class: 'btn btn-sec sm icon-only', type: 'button', 'data-act': 'history', title: COPY.history.open, 'aria-label': COPY.history.open, onclick: () => { pre.screen = 'history'; void loadHistory(); render(); } }, icon('history')) : null,
    more,
    tools || back ? cog() : null,
  );
}

/** Slop check is the screen shown. */
/** The home of tools: signed out, or signed in to an account without Pro, whose Journeys tile is Get Pro. */
const toolsHome = (shown = screen()) => shown === 'signed-out' || shown === 'not-pro';
const onSlop = () => toolsHome() && pre.out === 'slop';
/**
 * The detector's two settings (panel.html, worked by popup/popup.js): in the cog on Slop check, under the list on the
 * other screens that show Scan. The same elements, moved.
 */
const prefs = [...(document.querySelectorAll?.('#scan-prefs > .pref') ?? [])];
for (const control of prefs.flatMap((pref) => [...pref.querySelectorAll('button')])) control.dataset.act = control.id; // keeps its focus in a redraw

/** The cog's name: nothing says Account where there is none. */
const cogName = () => (onSlop() ? COPY.account.settings : account === null ? COPY.account.noAccount : COPY.account.title);
/** The cog, and the account popover under it while open. */
const cog = () => [
  el('button', { class: 'btn btn-sec sm icon-only', type: 'button', 'data-act': 'settings', title: cogName(), 'aria-label': cogName(), 'aria-haspopup': 'dialog', 'aria-expanded': pre.menu ? 'true' : 'false', 'aria-controls': pre.menu ? 'account-menu' : undefined, onclick: () => { if (pre.menu) closeMenu(); else openMenu(); } }, icon('cog')),
  ...(pre.menu ? accountMenu() : []),
];

/**
 * Where "Report an issue" sends the person: a new issue on the extension's own repository, which is public: it
 * carries the extension's version and nothing else of the person or their journeys.
 */
const helpUrl = () => `https://github.com/pbakaus/impeccable/issues/new?${new URLSearchParams({ body: `Extension version: ${chrome.runtime.getManifest?.()?.version ?? 'unknown'}\n\n` })}`;
/**
 * The account, in a popover under the cog: who is signed in, Report an issue, and Sign out last; on every screen
 * before Pro, Report an issue alone, under the detector's settings on Slop check. A click outside it, Esc, or the cog again closes it.
 */
function accountMenu() {
  const signedIn = account?.signedIn === true && account.pro !== false;
  return [
    el('div', { class: 'acct-scrim', 'aria-hidden': true, onclick: () => closeMenu() }),
    el('div', { class: `acct${onSlop() ? ' has-prefs' : ''}`, id: 'account-menu', role: 'dialog', 'aria-label': cogName() },
      signedIn && account.email ? el('p', { class: 'acct-who' }, el('small', { text: COPY.account.signedIn }), el('b', { 'data-email': true, text: account.email }),
        account.planLine ? el('small', { class: 'acct-plan', text: account.planLine }) : null) : null,
      onSlop() ? prefs : null,
      signedIn && screen() !== 'personas' ? button('your-personas', COPY.yours.title, 'sec full', openYours) : null,
      // The sites the person's own agent may always use, kept in Options: signed in with Pro, in a build that carries the agent.
      signedIn && account.pro === true && BUILD.agent ? button('agent-sites', COPY.account.sites, 'sec full', () => { void Promise.resolve(chrome.runtime.openOptionsPage?.()).catch(() => undefined); closeMenu(); }) : null,
      button('help', COPY.account.help, 'sec full', () => { void chrome.tabs.create({ url: helpUrl(), active: true }).catch(() => undefined); closeMenu(); }),
      signedIn ? button('sign-out', COPY.account.signOut, 'sec full', () => { void signOut(); }) : null),
  ];
}
/** Opens the account popover, focus on its first control (a setting on Slop check; Your personas, signed in; else Report an issue). */
function openMenu() {
  pre.menu = true;
  render();
  (app.querySelector('.acct [aria-checked="true"]') ?? app.querySelector('[data-act="your-personas"]') ?? app.querySelector('[data-act="help"]'))?.focus();
}
/** Closes it; focus goes back to the cog. */
function closeMenu() {
  pre.menu = false;
  render();
  app.querySelector('[data-act="settings"]')?.focus();
}

/** The detector's Scan (panel.html `#panel-scan`, driven by popup/popup.js): what the popup was, in Chrome's panel. */
function scanBox() {
  const box = document.getElementById('panel-scan');
  box.hidden = false;
  return el('div', { class: 'scan-wrap' }, box);
}
/**
 * The front tab is a page no extension can read, as the detector has it (popup/popup.js `blocked`), shown or not. Every
 * check then shows the detector's own Open a web page in place of its results, and starts by itself on the next page.
 */
const unread = () => document.getElementById('panel-scan')?.dataset?.state === 'blocked';
let wasUnread = false;
function reachable() {
  if (unread() === wasUnread) return;
  wasUnread = !wasUnread;
  const start = { check: runCheck, focus: openFocus, heat: openHeat }[toolsHome() ? outLens() : null];
  if (!start) return;
  if (wasUnread) park();
  render();
  if (!wasUnread) void start();
}
/** The top row on the screens before Pro: the page it is on, and the cog for Report an issue. */
const scanTop = () => el('div', { class: 'top' },
  hostOf(hereUrl) ? el('span', { class: 'where' }, COPY.top.walking, ' ', el('b', { text: hostOf(hereUrl) })) : null,
  el('span', { class: 'grow' }), cog());
/** The screens that show the detector or the home of tools. */
const SCANS = new Set(['signed-out', 'not-pro', 'terminal']);

/** Leaving a check takes its marks, look or colors off the page. */
function leaveLens() {
  if (checked) leaveCheck();
  if (focus) leaveFocus();
  if (heat) leaveHeat();
}
/** A copy Chrome won't update (loaded from the app's download): one quiet line when a newer one is out, opening the link it was drawn with. */
function updateLine() {
  const link = account?.update?.link;
  drawnUpdate = link ?? null;
  return link ? el('p', { class: 'line task', 'data-update': '' }, `${COPY.update.line} `,
    el('a', { href: link, onclick: (event) => { event.preventDefault(); void chrome.tabs.create({ url: link, active: true }).catch(() => undefined); } }, COPY.update.get)) : null;
}

/* ------------------------------ align check (REN-3110) ------------------------------ */

/**
 * Align check: `{ tab, url, page, state, rows, missed }`, state `checking`, `found`, `clean` or `failed`. One list in page
 * order of what align and optical found (background/service-worker.js `checkTab`, without the detector), on a page of its
 * own (`alignPage`), with gold marks on the page.
 */
/** Signed out, a check that fails on a page still loading goes on showing as at work (`held`): it runs again once the page has loaded. */
const stillLoading = () => pageLoading && toolsHome();
let checked = null;
let checkTurn = 0;
/**
 * A page that changes its own address says it has loaded at once, before it has drawn: a check waits until this long after
 * the address moved (`movedAt`), as Slop check does (popup/popup.js). `working` shows it as at work meanwhile.
 */
const SETTLE_MS = 700;
let movedAt = 0;
async function settle(working) {
  const left = () => movedAt + SETTLE_MS - Date.now();
  if (left() <= 0) return;
  working();
  render();
  while (left() > 0) await new Promise((done) => { setTimeout(done, left()); });
}
/** Another tab is in front than a check's own, or, for one that found none, than the one the panel had then (`seen`). */
const elsewhere = ({ tab, seen }) => here !== undefined && (tab ?? seen) !== here;
/**
 * The tab this panel belongs to (walks/toolbar.js opens it on one tab alone, and names it in the address). Another tab in front hides the panel,
 * so a check open in it goes off its page and draws on no other; with its tab back in front, it is on again.
 */
let ownTab = Number(params.get('tab')) || null;
const aside = (id = here) => ownTab !== null && id !== ownTab;
let wasAside = false;
function turned() {
  if (aside() === wasAside) return;
  wasAside = !wasAside;
  const start = { check: runCheck, focus: openFocus, heat: openHeat }[toolsHome() ? outLens() : null];
  if (!start) return;
  if (wasAside) park(); else void start();
}
/** What a check drew goes off the page until it is started again. Squint, Notan and Heat map each keep whether they were on. */
function park() {
  leaveCheck();
  focusTurn += 1;
  const looked = focus?.port;
  if (focus) Object.assign(focus, { port: null, picks: {}, copied: null });
  looked?.disconnect();
  heatTurn += 1;
  heatWork += 1;
  const heated = heat?.port;
  if (heat) heat = { ...heat, state: 'drawing', port: null, over: null, pick: null, copied: null };
  heated?.disconnect();
}

async function runCheck() {
  if (unread() || aside()) return;
  const turn = ++checkTurn;
  alignCards?.letGo(true);
  if (checked?.tab != null) void Promise.resolve(chrome.runtime.sendMessage({ action: 'align-clear', tabId: checked.tab })).catch(() => undefined);
  await settle(() => { checked = { tab: null, state: 'checking' }; });
  if (turn !== checkTurn) return;
  const loads = pageLoads;
  const [tab] = await Promise.resolve(chrome.tabs.query({ active: true, currentWindow: true })).catch(() => []);
  if (turn !== checkTurn || aside(tab?.id)) return;
  if (tab?.id == null) { checked = { tab: null, seen: here, page: pageOf(hereUrl), state: 'failed' }; render(); return; }
  // `seen` and `page`: the panel's own idea of the tab and page in front, so a move is noticed by what the panel hears
  // (Chrome's front tab can be ahead of it at the press).
  checked = { tab: tab.id, seen: here, url: tab.url ?? hereUrl, page: pageOf(hereUrl), state: 'checking' };
  render();
  const answer = await Promise.resolve(chrome.runtime.sendMessage({ action: 'check', tabId: tab.id, design: false })).catch(() => null);
  if (turn !== checkTurn) return;
  // The page loaded while it was checked, which can cut a part of the check short: once more, on the page as it is now.
  if (loads !== pageLoads && (answer?.ok !== true || answer.missed?.length)) { void runCheck(); return; }
  const failed = answer?.ok !== true || !Array.isArray(answer.rows);
  if (failed && stillLoading()) { checked.held = true; return; }
  if (failed) { checked = { ...checked, state: 'failed', why: answer?.why ?? '' }; render(); return; }
  await removed?.load();
  if (turn !== checkTurn) return;
  checked = { ...checked, state: answer.rows.length ? 'found' : 'clean', rows: answer.rows, missed: answer.missed ?? [] };
  markMisses();
  render();
}

function leaveCheck() {
  checkTurn += 1;
  alignCards?.render(alignList, [], [], alignActions);
  if (checked?.tab != null) void Promise.resolve(chrome.runtime.sendMessage({ action: 'align-clear', tabId: checked.tab })).catch(() => undefined);
  checked = null;
}

function checkBox() {
  // Opened, or another tab or page in front: a check of its own, never the old page's list.
  const moved = checked && checked.state !== 'checking' && (checked.seen !== here || pageOf(hereUrl) !== checked.page);
  if (moved || !checked) { checked = { ...(checked ?? {}), state: 'checking', rows: null }; queueMicrotask(() => void runCheck()); }
  const { state } = checked;
  if (state === 'found' || state === 'clean') return alignPage();
  return el('div', { class: 'align check', 'data-state': state }, state === 'checking' ? null : [
    el('h2', { class: 'scan-hd align-hd', role: 'status', 'aria-live': 'polite', text: COPY.check.failed(checked.why) }),
    el('div', { class: 'align-acts' }, el('span', { class: 'grow' }), button('check-again', COPY.check.again, 'quiet', () => { void runCheck(); })),
  ]);
}

/**
 * Align check's page, signed out: its question, how many things to fix with Copy, and a card for each kind of miss
 * (issue-cards.js, as Slop check's), in two groups. A part of the check that couldn't run has no group, and nothing here
 * says it was checked.
 */
const ALIGN_PARTS = ['alignment', 'optical'];
const alignList = el('div', { class: 'findings-list' });
const alignCards = globalThis.ImpeccableIssueCards?.create({
  heads: COPY.alignCheck.heads, where: COPY.alignCheck.where, pick: COPY.alignCheck.pick,
  words: Object.fromEntries(Object.entries(COPY.alignCheck.cards).map(([card, { now, gain }]) => [card, { draw: ALIGN_PAIRS[card], box: ALIGN_BOX, now, gain }])),
  group: (rows) => (rows.length ? ALIGN_PARTS.filter((part) => !checked?.missed?.includes(part)).map((part) => {
    const { name, clean } = COPY.alignCheck.groups[part];
    // Found, and all of it removed from the list: no group, as it doesn't line up by that.
    const found = checked.rows.some(({ kind }) => kind === part);
    const rules = Object.entries(COPY.alignCheck.cards).filter(([, card]) => card.part === part).map(([type, card]) => ({ type, name: card.name,
      items: rows.flatMap((row) => (row.miss.card === type ? [{ selector: row.where, label: COPY.alignCheck.place(row.miss), index: row.n - 1 }] : [])) })).filter(({ items }) => items.length);
    return { key: part, label: name, count: rules.reduce((sum, { items }) => sum + items.length, 0), none: found ? '' : clean, rules };
  }).filter(({ none, rules }) => none || rules.length) : []),
});
/** How a card lights its place on the page: pointed at (`peek`), selected (`held`), or null for nothing. All the page's side of it is content/align-overlay.js. */
function lightMiss(index, as) {
  if (checked?.tab == null) return;
  void Promise.resolve(chrome.runtime.sendMessage(as ? { action: 'align-focus', tabId: checked.tab, index, as } : { action: 'align-blur', tabId: checked.tab })).catch(() => undefined);
}
/** The findings taken off the list, kept for the page (issue-cards.js `removed`). `kept`: the rows still on it. */
const removed = globalThis.ImpeccableIssueCards?.removed;
// Slop check's are said in the same words (popup/popup.js, which can't import them).
if (removed) Object.assign(removed, { words: COPY.removed, left: COPY.alignCheck.left });
const isRemoved = ({ miss }) => removed?.has('align', checked.url, miss) === true;
const kept = () => checked.rows.filter((row) => !isRemoved(row));
/** The page's marks are of what is on the list. */
function markMisses() {
  void Promise.resolve(chrome.runtime.sendMessage({ action: 'align-marks', tabId: checked.tab, without: checked.rows.flatMap((row) => (isRemoved(row) ? [row.n - 1] : [])) })).catch(() => undefined);
}
async function takeOff(rows, back = false) {
  const at = checked;
  await removed.set('align', at.url, rows.map(({ miss }) => miss), back);
  if (checked !== at) return;
  markMisses();
  render();
}
/** A mark pointed at, or pressed, on the page: its card opens on it, and it is lit as from here. */
let markPointed = false;
function pointMark({ index, pick }) {
  const row = checked.rows[index];
  markPointed = !!row;
  const here = (item) => item.index === index;
  if (!row) { alignCards.reveal(null); alignCards.leave(); } else if (pick) alignCards.choose(row.miss.card, here); else alignCards.reveal(row.miss.card, here, true);
}
const alignActions = {
  remove: { words: COPY.removed, run: (items, _type, back) => takeOff(items.map(({ index }) => checked.rows[index]), back) },
  onLight: (selector, as, item) => lightMiss(item?.index, selector === null ? null : as),
  onCopy: (type) => copyMisses(kept().filter(({ miss }) => miss.card === type)),
};
let sayAlign = null;
async function copyMisses(rows) {
  try { await navigator.clipboard.writeText(COPY.alignCheck.forAgent(checked.url, rows)); } catch { sayAlign?.('uncopied'); return false; }
  return true;
}

function alignPage() {
  const words = COPY.alignCheck;
  const rows = kept();
  const n = rows.length;
  const off = checked.rows.filter(isRemoved);
  const again = button('check-again', words.again, 'sec', () => { void runCheck(); });
  const next = el('div', { class: `fc-next${n ? ' has' : ''}` });
  if (n) {
    const how = el('p', { class: 'ac-how', role: 'status', text: words.how(n) });
    const copy = button('check-copy', words.copy(n), 'gold', async () => { if (await copyMisses(rows)) sayAlign('copied'); });
    let back = null;
    sayAlign = (said) => {
      clearTimeout(back);
      how.textContent = said === 'copied' ? words.paste : said === 'uncopied' ? words.uncopied : words.how(n);
      how.classList.toggle('bad', said === 'uncopied');
      copy.textContent = said === 'copied' ? words.copied : words.copy(n);
      if (said) back = setTimeout(sayAlign, 2600);
    };
    next.append(el('b', { role: 'status', text: words.found(n) }), how, copy);
  } else {
    sayAlign = null;
    const ran = ALIGN_PARTS.filter((part) => !checked.missed.includes(part));
    const { clean, checked: done } = ran.length === 1 ? words.groups[ran[0]] : words;
    next.append(el('div', { class: 'fc-idle', role: 'status' }, el('span', { class: 'ac-ok' }, icon('check')), el('b', { text: off.length ? words.left : clean }), el('p', { text: done })));
  }
  const held = alignList.contains?.(document.activeElement) ? document.activeElement : null;
  alignCards?.render(alignList, rows, [], alignActions, off, checked.rows);
  // A redraw of the screen takes the list out of it and puts it back.
  if (held) queueMicrotask(() => { if (held.isConnected) held.focus({ preventScroll: true }); });
  const [first, second, marked] = words.question;
  return el('div', { class: 'fc ac', 'data-state': checked.state },
    el('h2', { class: 'fc-goal' }, first, el('br'), second, el('em', { text: marked })), next, again, n || off.length ? alignList : null);
}

/** A jump within a page keeps its check; another page does not, nor an app's own route (shared/findings-report.js). */
const { pageOf } = globalThis.ImpeccableReport;

/* ------------------------------ squint and notan test ------------------------------ */

/**
 * Squint test and Notan test: the whole page seen through the look the screen is (`focusLook`), from the moment it
 * opens (content/focus-overlay.js). `{ tab, path, state, view, last, port, tones }`: state `opening`, `on` or `failed`;
 * `view` the look held on the page, null for the page as it is, and `last` the one to go back to; `port` holds it there,
 * and closing it takes it off. `tones` are Notan's cut-offs, of the page at `path`.
 * While a look is on, a click on the page picks what it is about, one for each look (`picks`): the page sends what it is
 * over the port, and says when it has gone. `copied`: how the last press of Copy went, until something else happens.
 */
let focus = null;
let focusTurn = 0;
/** Draws the look's screen as it now is. */
let drawFocus = null;
let focusCopied = null;
/** As content/select.js has it. */
const pathOf = (url) => pageOf(url).replace(/\?[^#]*/, '');
/** The look of the screen that is open: Notan test's, else Squint test's. */
const focusLook = () => (pre.out === 'notan' ? 'notan' : 'squint');

async function openFocus() {
  if (unread() || aside()) return;
  const turn = ++focusTurn;
  const loads = pageLoads;
  const was = focus;
  was?.port?.disconnect();
  focus = { tab: null, seen: here, path: pathOf(hereUrl), state: 'opening', view: was ? was.view : focusLook(), last: focusLook(), port: null, tones: null, picks: {}, copied: null };
  drawFocus?.();
  if (was?.state === 'failed') render();
  const [tab] = await Promise.resolve(chrome.tabs.query({ active: true, currentWindow: true })).catch(() => []);
  if (turn !== focusTurn || aside(tab?.id)) return;
  focus.tab = tab?.id ?? null;
  const answer = tab?.id == null ? null : await Promise.resolve(chrome.runtime.sendMessage({ action: 'focus', tabId: tab.id })).catch(() => null);
  if (turn !== focusTurn) return;
  if (!answer?.ok) {
    if (loads !== pageLoads) { void openFocus(); return; }
    focus.state = 'failed';
    render();
    return;
  }
  const port = chrome.tabs.connect(tab.id, { name: 'impeccable-focus', frameId: 0 });
  port.onMessage?.addListener((msg) => {
    if (focus?.port !== port || !['squint', 'notan'].includes(msg?.look)) return;
    setPick(msg.look, msg.pick ?? null);
  });
  port.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    if (focus?.port !== port) return;
    // The page went, and what was picked on it. The next one opens it as it finishes loading, or now if it already has.
    focus.port = null;
    focus.picks = {};
    focus.copied = null;
    drawFocus?.();
    if (loads !== pageLoads) void openFocus();
  });
  Object.assign(focus, { state: 'on', port, tones: answer.tones });
  lookOver();
}

/** The look on the page as the panel has it. Notan on another page than its cut-offs are of finds that page's own. */
function lookOver() {
  if (!focus?.port) return;
  const { view } = focus;
  if (view === 'notan' && focus.path !== pathOf(hereUrl)) { void openFocus(); return; }
  focus.port.postMessage({ view, tones: focus.tones });
}

/** What a look's click picked on the page, or null: nothing any more. */
function setPick(look, pick) {
  focus.picks[look] = pick;
  focus.copied = null;
  drawFocus?.(true);
}
function unpick() {
  const look = focusLook();
  if (!focus?.picks[look]) return;
  focus.port?.postMessage({ clear: look });
  setPick(look, null);
}
async function copyPick() {
  const look = focusLook();
  const pick = focus?.picks[look];
  if (!pick) return;
  const said = await navigator.clipboard.writeText(COPY.focus.forAgent(pageOf(hereUrl), look, pick)).then(() => 'copied', () => 'uncopied');
  if (focus?.picks[look] !== pick) return;
  focus.copied = said;
  drawFocus?.();
  clearTimeout(focusCopied);
  if (said === 'copied') focusCopied = setTimeout(() => { if (focus?.copied === 'copied') { focus.copied = null; drawFocus?.(); } }, 2600);
}
// Esc takes back the pick, here as on the page. The cog's menu, open over it, has Esc first.
document.addEventListener?.('keydown', (event) => { if (event.key !== 'Escape' || pre.menu) return; if (focus) unpick(); if (heat) unheat(); }, true);

function leaveFocus() {
  focusTurn += 1;
  focus?.port?.disconnect();
  focus = drawFocus = null;
}

/**
 * The box under a check that asks for a click on the page (Squint test, Notan test, Heat map): what to click, or what was, with its
 * request. Answers how to draw it, which it does again only when it says something else: `what` it is about (a new one
 * comes in with a move), the `pick` if there is one and what it `says`, how the last press of Copy went (`copied`), else
 * what to `ask` and `how`. `rest`: a button that is always there, for the focus of one that goes.
 */
function pickBox(next, box, rest, name, onCopy, onClear) {
  const words = COPY.focus;
  let drawn = null;
  let was = null;
  return ({ what, pick, says, copied, ask, how }) => {
    const about = JSON.stringify(what);
    const now = JSON.stringify([about, says, copied]);
    if (now === drawn) return;
    const same = drawn !== null && was === about;
    drawn = now;
    was = about;
    const held = next.contains?.(document.activeElement) ? document.activeElement.dataset.act : null;
    next.classList.toggle('has', !!pick);
    next.classList.toggle('in', false);
    if (pick) {
      const clear = el('button', { class: 'fc-x', type: 'button', 'data-act': `${name}-clear`, 'aria-label': words.clear, title: words.clear, onclick: onClear }, icon('close'));
      const title = pick.text ? `“${pick.text}”` : pick.kind;
      next.replaceChildren(el('div', { class: 'fc-who' }, pick.text ? el('small', { text: pick.kind }) : null, el('b', { title, text: title }), clear),
        el('p', { class: 'fc-msg', text: copied === 'copied' ? words.paste : copied === 'uncopied' ? words.uncopied : says }),
        button(`${name}-copy`, copied === 'copied' ? words.copied : words.copy, 'gold', () => { void onCopy(); }));
    } else {
      const idle = el('div', { class: 'fc-idle' }, el('b', { text: ask }), how ? el('p', { text: how }) : null);
      idle.insertAdjacentHTML?.('afterbegin', POINT);
      next.replaceChildren(idle);
    }
    if (!same && box.classList.contains('moves')) { void next.offsetWidth; next.classList.toggle('in', true); }
    if (held) (next.querySelector(`[data-act="${held}"]`) ?? rest).focus({ preventScroll: true });
  };
}

/** Did you know?, under a check's box: its picture, the fact, who says it, and what it means for their page. */
function knowCard(pair, { fact, by, link, role, ours }) {
  const words = COPY.focus;
  const picture = el('div', { class: 'fc-pict', 'aria-hidden': 'true' }, el('div', { class: 'fc-lab' }, el('b', { text: words.stands }), el('span', { text: words.lost })));
  picture.insertAdjacentHTML?.('afterbegin', pair);
  return el('section', { class: 'fc-know', 'aria-labelledby': 'fc-know' }, el('h2', { id: 'fc-know', text: words.know }),
    el('div', { class: 'fc-why' }, picture, el('div', { class: 'fc-say' }, el('strong', { text: fact }),
      el('span', { class: 'fc-by' }, el('a', { href: link, target: '_blank', rel: 'noreferrer', text: by }), role), el('p', { text: ours }))));
}

/**
 * How a check that asks opens: its one question, a Yes that ends at "You're good." and a No, in gold, that runs down to
 * what to select (panel.css draws the dotted lines and arrows).
 */
function askFlow({ question, marked: part, step, stepMarked }) {
  const words = COPY.focus;
  const marked = (tag, cls, text, em) => { const [before, after] = text.split(em); return el(tag, { class: cls }, before, el('em', { text: em }), after); };
  return [marked('h1', 'fc-goal', question, part),
    el('div', { class: 'fc-flow' }, el('i', { class: 'fc-down', 'aria-hidden': 'true' }),
      el('p', { class: 'fc-yes' }, el('i', { 'aria-hidden': 'true' }), el('span', { class: 'fc-tag', text: words.yes }), el('i', { 'aria-hidden': 'true' }), el('span', { class: 'fc-good', text: words.good })),
      el('span', { class: 'fc-tag fc-no', text: words.no })),
    marked('h2', 'fc-goal fc-step', step, stepMarked)];
}

function focusBox() {
  // Another tab came to the front: the look goes there, or is tried there if it failed.
  if (focus && elsewhere(focus)) queueMicrotask(() => { if (focus && elsewhere(focus)) void openFocus(); });
  if (focus?.state === 'failed') {
    return el('div', { class: 'views', 'data-state': 'failed' }, el('h2', { class: 'scan-hd views-hd', role: 'status', text: COPY.views.failed }),
      el('div', { class: 'align-acts' }, el('span', { class: 'grow' }), button('focus-again', COPY.home.retry, 'quiet', () => { void openFocus(); })));
  }
  const words = COPY.focus;
  const look = focusLook();
  const off = button('focus-off', '', 'sec', () => { focus.view = focus.view ? null : focus.last; paint(); });
  const next = el('div', { class: 'fc-next', 'aria-live': 'polite' });
  const box = el('div', { class: 'fc asks' }, ...askFlow(words[look]), next, knowCard(PAIRS[look], words[look].why), off);
  const drawNext = pickBox(next, box, off, 'focus', copyPick, unpick);
  const draw = () => {
    const seen = focus ? focus.view : look;
    off.textContent = seen ? words.hide : words.show;
    const pick = focus?.picks?.[look];
    drawNext({ what: [look, pick ?? !!seen], pick, says: words[look].next, copied: focus?.copied, ask: words.click, how: seen ? null : words.off });
  };
  const paint = () => { box.classList.add('moves'); if (focus) focus.copied = null; draw(); lookOver(); };
  drawFocus = (moves) => { if (moves) box.classList.add('moves'); draw(); };
  draw();
  return box;
}

/* ------------------------------ heat map ------------------------------ */

/**
 * Heat map, signed out: how strongly each part of what is on screen stands out, in colors over the page
 * (content/heat-overlay.js), from the moment it opens. `{ tab, state, on, port, stale, over, pick, copied }`: state
 * `drawing`, `drawn` or `failed`; `port` holds it on the page, and closing it takes it off; `stale`, the page moved while it
 * was off. `over` and `pick` are what the pointer is on and what was clicked there, each with its score `t`, 0 to 1, and
 * that score's color.
 */
let heat = null;
let heatTurn = 0;
let heatWork = 0;
let drawHeat = null;

async function openHeat() {
  if (unread() || aside()) return;
  const turn = ++heatTurn;
  const loads = pageLoads;
  const was = heat;
  heat = { tab: null, seen: here, state: 'drawing', on: was?.on ?? true, port: null, stale: false, over: null, pick: null, copied: null };
  was?.port?.disconnect();
  render();
  const [tab] = await Promise.resolve(chrome.tabs.query({ active: true, currentWindow: true })).catch(() => []);
  if (turn !== heatTurn || aside(tab?.id)) return;
  heat.tab = tab?.id ?? null;
  const answer = tab?.id == null ? null : await Promise.resolve(chrome.runtime.sendMessage({ action: 'heat-open', tabId: tab.id })).catch(() => null);
  if (turn !== heatTurn) return;
  if (!answer?.ok) { if (loads !== pageLoads) void openHeat(); else failHeat(); return; }
  const port = chrome.tabs.connect(tab.id, { name: 'impeccable-heat', frameId: 0 });
  heat.port = port;
  port.onMessage?.addListener((msg) => {
    if (heat?.port !== port) return;
    if ('over' in msg) heat.over = msg.over;
    if ('pick' in msg) {
      // The same one at another score, as the page moved: how Copy went stands.
      if (msg.pick?.selector !== heat.pick?.selector) heat.copied = null;
      heat.pick = msg.pick;
    }
    drawHeat?.(true);
  });
  port.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    if (heat?.port !== port) return;
    // The page went. The next one is worked out as it finishes loading, or now if it already has.
    heat = { ...heat, state: 'drawing', port: null, over: null, pick: null, copied: null };
    heatWork += 1;
    if (loads !== pageLoads) void openHeat(); else render();
  });
  port.postMessage({ on: heat.on });
  void workHeat();
}

/** On a page still loading it goes on showing as at work: it is made again once the page has loaded. */
function failHeat() {
  heat.port?.disconnect();
  heat.port = null;
  if (stillLoading()) return;
  heat.state = 'failed';
  render();
}

/** What is on screen now, worked out and drawn there. The page moving meanwhile asks again as it rests, and Chrome's two captures a second are waited for. */
async function workHeat(tries = 4) {
  if (!heat?.port) return;
  if (!heat.on && heat.state === 'drawn') { heat.stale = true; return; }
  const work = ++heatWork;
  const { port } = heat;
  const answer = await Promise.resolve(chrome.runtime.sendMessage({ action: 'heat', tabId: heat.tab })).catch(() => null);
  if (work !== heatWork || heat?.port !== port) return;
  if (answer?.ok) {
    heat.stale = false;
    if (heat.state !== 'drawn') { heat.state = 'drawn'; render(); }
    return;
  }
  // Another tab is in front: it is opened there.
  if (answer?.why === 'moved' || answer?.why === 'hidden') return;
  if (tries > 1) setTimeout(() => { if (work === heatWork && heat?.port === port) void workHeat(tries - 1); }, 550);
  else failHeat();
}

function unheat() {
  if (!heat?.pick) return;
  heat.port?.postMessage({ clear: true });
  Object.assign(heat, { pick: null, copied: null });
  drawHeat?.(true);
}
async function copyHeat() {
  const pick = heat?.pick;
  if (!pick) return;
  const said = await navigator.clipboard.writeText(COPY.heat.forAgent(pageOf(hereUrl), pick)).then(() => 'copied', () => 'uncopied');
  if (heat?.pick?.selector !== pick.selector) return;
  heat.copied = said;
  drawHeat?.();
  clearTimeout(heat.copiedFor);
  if (said === 'copied') heat.copiedFor = setTimeout(() => { if (heat?.copied === 'copied') { heat.copied = null; drawHeat?.(); } }, 2600);
}

function leaveHeat() {
  heatTurn += 1;
  heatWork += 1;
  const was = heat;
  heat = drawHeat = null;
  was?.port?.disconnect();
}

function heatBox() {
  const words = COPY.heat;
  drawHeat = null;
  // Another tab came to the front: it goes there.
  if (heat && elsewhere(heat)) queueMicrotask(() => { if (heat && elsewhere(heat)) void openHeat(); });
  if (heat?.state === 'failed') {
    const gone = el('div', { class: 'hm-none', 'data-state': 'failed', role: 'status' }, el('h2', { text: words.failed }), el('p', { text: words.failedHow }), button('heat-again', words.again, 'sec', () => { void openHeat(); }));
    gone.insertAdjacentHTML?.('afterbegin', HEAT_NONE);
    return gone;
  }
  if (heat?.state !== 'drawn') return el('div', { 'data-state': 'drawing' });
  const ring = el('span', { class: 'hm-ring' });
  const pin = el('span', { class: 'hm-pin' });
  const how = el('a', { class: 'hm-how', href: words.page, target: '_blank', rel: 'noreferrer', 'aria-label': words.howSpoken, text: words.how });
  how.insertAdjacentHTML?.('beforeend', OUT);
  const key = el('div', { class: 'hm-key' }, el('div', { class: 'hm-bar', role: 'img', 'aria-label': words.bar }, ring, pin),
    el('div', { class: 'hm-ends' }, el('span', { text: words.from }), how, el('b', { text: words.to })));
  const next = el('div', { class: 'fc-next', 'aria-live': 'polite' });
  const off = button('heat-off', '', 'sec', () => {
    heat.on = !heat.on;
    heat.copied = null;
    heat.port?.postMessage({ on: heat.on });
    if (heat.on && heat.stale) void workHeat();
    draw(true);
  });
  const box = el('div', { class: 'fc asks hm', 'data-state': 'drawn' }, ...askFlow(words), next, key, knowCard(HEAT_PAIR, words.why), off);
  const drawNext = pickBox(next, box, off, 'heat', copyHeat, unheat);
  /** A mark at its place on the bar, inside the bar's round ends. One just shown starts there, without the slide. */
  const at = (mark, t) => {
    if (!mark.classList.contains('on')) { mark.classList.add('set'); mark.style.left = `calc(13px + (100% - 26px) * ${t.toFixed(3)})`; void mark.offsetLeft; mark.classList.remove('set'); }
    mark.style.left = `calc(13px + (100% - 26px) * ${t.toFixed(3)})`;
  };
  const draw = (moves) => {
    if (!heat) return;
    if (moves) box.classList.add('moves');
    const { on, over, pick, copied } = heat;
    key.classList.toggle('off', !on);
    if (pick) { at(pin, pick.t); pin.style.background = `rgb(${pick.color.join(' ')})`; }
    pin.classList.toggle('on', !!pick);
    if (on && over) at(ring, over.t);
    ring.classList.toggle('on', !!(on && over));
    drawNext({ what: pick ? pick.selector : on, pick, says: pick && words.next(pick), copied, ask: COPY.focus.click, how: on ? null : words.off });
    off.textContent = on ? words.hide : words.show;
  };
  drawHeat = draw;
  draw();
  return box;
}

function button(action, text, kind = 'sec', onclick = () => act(action)) {
  return el('button', { class: `btn btn-${kind}`, type: 'button', 'data-act': action, text, onclick });
}

/* ------------------------------ before a walk ------------------------------ */

const picked = () => pre.personas?.[pre.pick] ?? null;
/** Picks a persona, and with it how it sees the page and its screen, from its card: the person may change both for this journey. */
function choose(i) {
  pre.pick = i;
  pre.aboutOpen = false;
  foldRun += 1;
  pre.sees = SEES_OF[pre.personas?.[i]?.sees] ?? 'normal';
  pre.width = SCREEN_OF[pre.personas?.[i]?.device] ?? ownWidth;
}
/** How a walk names its persona: the person's own by slug; an app's by slug and its app, as slugs repeat across apps. */
const refOf = (person) => (person.mine ? { mine: person.slug } : person.slug ? { own: person.slug, ...(person.app ? { app: person.app } : {}) } : null);

const appKey = (app) => `${app.workspace}/${app.repo}/${app.app}`;
const appRef = (app) => ({ workspace: app.workspace, repo: app.repo, app: app.app });
/** An app's own personas, without the six everyone has or the person's own. */
const castOf = (answer) => (answer?.ok ? answer.personas.filter((person) => !person.default && !person.mine && refOf(person)) : null);

/** The site whose personas were last asked for, so another tab on it asks nothing again. */
let asked = null;
/** The app chosen for a site (chrome.storage.local `appForSite`), kept or forgotten. */
async function keepApp(site, app) {
  const { appForSite = {} } = await Promise.resolve(chrome.storage.local.get('appForSite')).catch(() => ({}));
  const next = { ...appForSite };
  if (app) next[site] = { ...appRef(app), name: app.name }; else delete next[site];
  await Promise.resolve(chrome.storage.local.set({ appForSite: next })).catch(() => undefined);
}
const forgetApp = (site) => { void keepApp(site, null); };
/** This machine (`isLoopback`) or a `.test` name: the six defaults and the person's own, whatever app was chosen there. */
const localSite = (site) => { try { const host = new URL(site).hostname; return isLoopback(host) || host.endsWith('.test'); } catch { return false; } };

/** The personas for the tab's address, or of the app chosen for it; the one picked stays picked where it is still listed. */
async function loadPersonas() {
  // Asked again after a list that didn't load: the mark while it comes, not the failure.
  if (pre.personas === null) { pre.personas = undefined; if (screen() === 'home') render(); }
  const site = siteOf(hereUrl);
  const chosen = site && !localSite(site) ? (await Promise.resolve(chrome.storage.local.get('appForSite')).catch(() => null))?.appForSite?.[site] : null;
  const [answer, theirs] = await Promise.all([
    chrome.runtime.sendMessage({ account: 'personas', url: site }).catch(() => null),
    chosen ? chrome.runtime.sendMessage({ account: 'personas', app: appRef(chosen) }).catch(() => null) : null,
  ]);
  // An answer for an address the tab has since left: asked again for the new one.
  if (siteOf(hereUrl) !== site) { await loadPersonas(); return; }
  // Once a plan is asked for, its persona is fixed: an answer that comes then changes nothing. Under a walk, only a
  // list still coming is kept, for the home after it.
  if (pre.screen === 'planning' || pre.screen === 'plan' || (isLive(view) && pre.personas !== undefined)) return;
  asked = site;
  const was = picked();
  pre.personas = answer?.ok ? answer.personas.filter((person) => refOf(person)) : null;
  // The app the person chose for this address: its personas, then their own. One that has none any more is forgotten
  // here, and the defaults the server sent stand.
  const cast = castOf(theirs);
  if (pre.personas && cast?.length) pre.personas = [...cast, ...pre.personas.filter((person) => person.mine)];
  else if (chosen && cast) forgetApp(site);
  pre.failed = answer?.why ?? null;
  const at = was ? pre.personas?.findIndex((person) => person.slug === was.slug) ?? -1 : -1;
  if (at >= 0) pre.pick = at; else choose(0);
  if (!isLive(view)) render();
  if (!facesWaited && !faceWait) waitForFaces();
}

/**
 * A persona of the person's own gets its photo drawn on the server after it is made (about 4–25 s), and so does a default
 * the server hasn't drawn yet (its first read draws them): until then it shows its letter. While one has no face and the
 * home or Make a persona shows, the list is asked again after each of these waits, with the faces of those still without
 * one only, and each face that has come is swapped in where its letter
 * is, nothing else redrawn. The waits running out leave the letter, and say nothing.
 */
/**
 * A persona whose face the waits ask for again: the person's own, or a default (`default:` slugs). The re-ask is the
 * list with no address, which holds exactly those two kinds; an app's persona may share a slug with another app's.
 */
function waitsForFace(person) { return Boolean(person?.slug && !person.face && (person.mine || person.slug.startsWith('default:'))); }
const FACE_WAITS = [3000, 6000, 12000, 20000];
/** The waits under way (its timer, kept while its ask is out), and which run it is: a fresh start ends the one before. */
let faceWait = null;
let faceRun = 0;
/** Set when the waits ran out, so a list asked for again later does not start them over; a persona made does. */
let facesWaited = false;
const ownFaceless = () => [pre.made, ...(pre.personas ?? []), ...(pre.yours ?? [])].some(waitsForFace);
const facelessSlugs = () => [...new Set([pre.made, ...(pre.personas ?? []), ...(pre.yours ?? [])].filter(waitsForFace).map((each) => each.slug))];
const facesShow = () => screen() === 'home' || screen() === 'make' || screen() === 'personas';
function waitForFaces(round = 0, run = (faceRun += 1)) {
  if (run !== faceRun) return;
  clearTimeout(faceWait);
  faceWait = null;
  if (stubbed || !ownFaceless() || !facesShow()) return;
  if (round >= FACE_WAITS.length) { facesWaited = true; return; }
  faceWait = setTimeout(async () => {
    if (!ownFaceless() || !facesShow()) { faceWait = null; return; }
    const answer = await chrome.runtime.sendMessage({ account: 'personas', faceless: facelessSlugs() }).catch(() => null);
    if (run !== faceRun) return;
    // A list that didn't come leaves the letters as they are: the next wait asks again.
    const listed = answer?.ok ? answer.personas : [];
    const mine = listed.filter((each) => each.mine);
    const faces = new Map(listed.filter((each) => each.face && each.slug).map((each) => [each.slug, each.face]));
    // The create answers the name and role only: the full profile comes with the list, so each of theirs takes its card from it.
    const cards = new Map(mine.map((each) => [each.slug, { name: each.name, role: each.role, ...(each.about ? { about: each.about } : {}) }]));
    const dressed = (each) => (!each?.slug ? each : { ...each, ...(each.mine ? cards.get(each.slug) : null), ...(!each.face && faces.has(each.slug) ? { face: faces.get(each.slug) } : {}) });
    if (pre.made) pre.made = dressed(pre.made);
    if (pre.personas) pre.personas = pre.personas.map(dressed);
    if (pre.yours) pre.yours = pre.yours.map(dressed);
    for (const node of app.querySelectorAll('[data-face]')) {
      const slug = node.getAttribute('data-face');
      if (!faces.has(slug)) continue;
      const size = Number(/width:(\d+)px/.exec(node.getAttribute('style'))?.[1]);
      node.setAttribute('style', face({ face: faces.get(slug) }, size, node.getAttribute('data-mood')).getAttribute('style'));
      node.replaceChildren();
    }
    for (const line of app.querySelectorAll('.who-about[data-slug]')) {
      const card = cards.get(line.getAttribute('data-slug'));
      const person = card && (pre.personas ?? []).find((each) => each.slug === line.getAttribute('data-slug'));
      if (person && line.getAttribute('data-full') !== aboutWords(person)) { line.setAttribute('data-full', aboutWords(person)); trimAbout(); }
    }
    for (const hero of app.querySelectorAll('.hero[data-slug]')) {
      const card = cards.get(hero.getAttribute('data-slug'));
      if (!card) continue;
      for (const [cls, text] of [['name', card.name], ['about', card.about || card.role]]) { const node = hero.querySelector(`.${cls}`); if (node && node.textContent !== text) node.textContent = text; }
    }
    retip();
    waitForFaces(round + 1, run);
  }, FACE_WAITS[round]);
}

/** Why a persona wasn't made, in one line: anything the person can't fix here is "try again later". */
const UNMADE = { short: COPY.make.short, scope: COPY.make.scope, 'not-pro': COPY.why['not-pro'] };
const unmade = (answer) => (answer?.why === 'limit' ? COPY.make.limit(answer.max) : UNMADE[answer?.why] ?? COPY.make.later);
/** How many personas of their own the server lets a person have: its word on a refusal, else the 3 it allows today. */
let ownMax = 3;

/** Make a persona: the description becomes the person's own persona (the draft takes up to about half a minute), drawn in place. */
async function make(box) {
  if (pre.making) return;
  hush();
  pre.describe = (box.value ?? pre.describe).trim();
  if (!pre.describe) { box.focus(); return; }
  pre.making = true;
  pre.note = '';
  render();
  const answer = await chrome.runtime.sendMessage({ account: 'create', description: pre.describe, device: pre.device, ...(pre.disability !== 'none' ? { disability: pre.disability } : {}) }).catch(() => null);
  pre.making = false;
  if (!answer?.ok) { if (answer?.why === 'limit' && Number.isInteger(answer.max)) ownMax = answer.max; pre.note = unmade(answer); render(); return; }
  pre.describe = '';
  pre.made = answer.persona ?? null;
  render();
  facesWaited = false;
  waitForFaces();
}

/** Home again; with `list` (the persona just made first, or an app's), the grid shows it, its first picked. */
function goHome(list) {
  if (list) { pre.personas = list; choose(0); }
  Object.assign(pre, { screen: 'home', made: null, note: '', modal: false, appsOpen: false });
  render();
}

/** Confirm: the persona made goes first in the grid, picked. */
const confirmMade = () => goHome([pre.made, ...(pre.personas ?? []).filter((each) => !(each.mine && each.slug === pre.made.slug))]);

/**
 * The person's apps, asked each time Make a persona opens: none unless one of them has personas of its own, asked app by
 * app (without faces) until one has. Set once, so "Use a persona from your app" never shows and goes.
 */
async function loadApps() {
  const answer = await chrome.runtime.sendMessage({ account: 'apps' }).catch(() => null);
  const apps = answer?.ok ? answer.apps : null;
  let cast = false;
  for (const one of apps ?? []) {
    cast = Boolean(castOf(await chrome.runtime.sendMessage({ account: 'personas', app: appRef(one), faceless: [] }).catch(() => null))?.length);
    if (cast) break;
  }
  pre.apps = apps && (cast ? apps : []);
  appsAsked = false;
  if (screen() === 'make' || screen() === 'home') render();
}
let appsAsked = false;
/** At the limit of their own, only an app's personas are left: the + stays open once one of their apps has some. */
const ownFull = () => (pre.personas ?? []).filter((each) => each.mine).length >= ownMax;

/** One app's personas, in the modal. */
async function openApp(one) {
  const key = appKey(one);
  Object.assign(pre, { app: key, appsOpen: false, appPersonas: undefined });
  render();
  const answer = await chrome.runtime.sendMessage({ account: 'personas', app: appRef(one) }).catch(() => null);
  if (pre.app !== key) return;
  pre.appPersonas = castOf(answer);
  if (screen() !== 'make') return;
  render();
  app.querySelector('[data-act="apps"]')?.focus();
}

/** Use these personas: home shows the app's, then the person's own, the first picked; kept for this address unless it is local. */
function useApp() {
  const app = pre.apps.find((each) => appKey(each) === pre.app);
  // The site the modal was opened on: the tab may have moved since.
  const site = pre.modalSite;
  goHome([...pre.appPersonas, ...(pre.personas ?? []).filter((each) => each.mine)]);
  if (site && !stubbed && !localSite(site)) void keepApp(site, app);
}

/** Closes the modal; focus goes back to the button that opened it. */
const shut = () => { Object.assign(pre, { modal: false, appsOpen: false }); render(); app.querySelector('[data-act="from-app"]')?.focus(); };
// Escape closes the modal wherever the focus is, and the account popover; on Your personas it answers No.
document.addEventListener?.('keydown', (event) => { if (event.key === 'Escape' && pre.modal && screen() === 'make') shut(); else if (event.key === 'Escape' && pre.menu) closeMenu(); else if (event.key === 'Escape' && pre.sure && screen() === 'personas') keep(pre.sure); });

/** "Use a persona from your app": a dropdown of the apps, the one picked's personas, and Use these personas. */
function appModal() {
  const chosen = pre.apps?.find((app) => appKey(app) === pre.app);
  const list = pre.appPersonas;
  const ready = Boolean(chosen && list?.length);
  return el('div', { class: 'scrim', onclick: (event) => { if (event.target === event.currentTarget) shut(); } },
    el('div', { class: 'modal', role: 'dialog', 'aria-modal': 'true', 'aria-labelledby': 'modal-title',
      onkeydown: (event) => { if (event.key === 'Escape') shut(); } },
      el('div', { class: 'modal-head' }, el('h2', { id: 'modal-title', text: COPY.make.fromApp }),
        el('button', { class: 'btn btn-sec sm icon-only', type: 'button', 'data-act': 'close', title: COPY.make.close, 'aria-label': COPY.make.close, onclick: shut }, icon('close'))),
      el('div', { class: 'drop' },
        el('button', { class: 'pick-app', type: 'button', 'data-act': 'apps', 'aria-haspopup': 'true', 'aria-expanded': pre.appsOpen ? 'true' : 'false', onclick: () => { pre.appsOpen = !pre.appsOpen; render(); } },
          el('span', { class: chosen ? '' : 'ph', text: chosen?.name ?? COPY.make.pickApp }), icon('down')),
        pre.appsOpen ? el('ul', { class: 'apps', 'aria-label': COPY.make.fromApp }, (pre.apps ?? []).map((app, i) => el('li', {},
          el('button', { type: 'button', 'data-act': `app-${i}`, 'aria-pressed': appKey(app) === pre.app ? 'true' : 'false', onclick: () => { void openApp(app); } }, app.name)))) : null),
      !chosen ? null : list === undefined ? el('div', { class: 'modal-mid' }, dots()) : !list?.length ? el('p', { class: 'task modal-mid', text: list === null ? COPY.make.appFailed : COPY.make.appNone })
        : grid(list.map((each) => el('span', { class: 'cast-one', role: 'listitem' }, face(each, sized(list.length)), el('span', { class: 'cast-name', text: each.name }))), { role: 'list', 'aria-label': chosen.name }, list.length),
      el('div', { class: 'pair' }, button('cancel', COPY.make.cancel, 'sec', shut),
        el('button', { class: 'btn btn-gold', type: 'button', 'data-act': 'use-these', disabled: !ready, text: COPY.make.useThese, onclick: useApp }))));
}

const dots = () => el('span', { class: 'dots' }, el('i'), el('i'), el('i'));

/** A person, soft shapes only: a round head over a rounded shoulder curve, centred in its 24 × 24 box. */
function silhouette() {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('class', 'who');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  const head = document.createElementNS(SVG, 'circle');
  for (const [key, value] of [['cx', '12'], ['cy', '7.6'], ['r', '3.8']]) head.setAttribute(key, value);
  const shoulders = document.createElementNS(SVG, 'path');
  shoulders.setAttribute('d', 'M4.6 18.6c0-3.4 3.3-5.6 7.4-5.6s7.4 2.2 7.4 5.6c0 1-.8 1.8-1.8 1.8H6.4c-1 0-1.8-.8-1.8-1.8z');
  svg.append(head, shoulders);
  return svg;
}
/** The face a persona not made yet has; `cls` adds the shimmer while it's made. */
const blank = (cls = '') => el('span', { class: `face blank ${cls}`.trim(), 'aria-hidden': true, style: 'width:112px;height:112px;' }, silhouette());

/**
 * Make a persona, laid out as the home: the intro plays where the face will be until it's made, a shimmer shows while
 * it's made, then who was made, with Confirm. Top right, a button to use an app's personas instead.
 */
function maker() {
  const made = pre.made;
  const box = el('textarea', { class: 'text', rows: 3, maxlength: 1500, placeholder: voice ? COPY.voice.listening : COPY.make.describe, 'aria-label': COPY.make.describe, disabled: pre.making, oninput: (event) => { pre.describe = event.target.value; voice?.retype(pre.describe); } });
  box.value = pre.describe;
  box.addEventListener('keydown', (event) => { if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); void make(box); } });
  const create = el('button', { class: 'btn btn-gold', type: 'button', 'data-act': 'make', disabled: pre.making, text: COPY.make.action, onclick: () => { void make(box); } });
  const intro = !made && !pre.making && !ownFull() ? introHero() : null;
  const hero = made ? el('div', { class: 'hero', 'data-slug': made.slug }, face(made, 112), el('span', { class: 'name', text: made.name }), el('p', { class: 'about', text: made.about || made.role }), traits())
    : pre.making ? el('div', { class: 'hero is-making', role: 'status', 'aria-label': COPY.make.making }, blank('skel'), el('span', { class: 'skel skel-name' }), el('span', { class: 'skel skel-line' }), el('span', { class: 'skel skel-line short' }))
      : intro?.hero ?? el('div', { class: 'hero' }, blank());
  // While the intro plays, the box is there but unseen and out of reach; it fades in as the last line settles.
  const plays = intro && !still();
  const wait = plays ? intro.left : 0;
  clearTimeout(introWait);
  introWait = wait > 0 ? setTimeout(revealBox, wait) : null;
  const parts = [
    made || pre.making ? el('div', { class: 'top' }) : top(hereUrl, { back: () => goHome(), none: null,
      more: !pre.apps?.length ? null : button('from-app', COPY.make.fromApp, 'sec sm', () => { Object.assign(pre, { modal: true, appsOpen: false, modalSite: siteOf(hereUrl) }); render(); app.querySelector('[data-act="apps"]')?.focus(); }) }),
    el('div', { class: 'middle' }, hero),
    made ? el('div', { class: 'box' }, button('confirm', COPY.make.confirm, 'gold full tall', confirmMade)) : el('div', { class: plays ? 'box waits' : 'box', inert: wait > 0, style: plays ? `animation-delay:${wait}ms` : undefined },
            // At the limit, picking an app's personas is all that's left here: the limit stands where the form was.
      ownFull() && !pre.making ? el('p', { class: 'err below', role: 'status', 'data-state': 'full', text: COPY.make.limit(ownMax) }) : [
        el('div', { class: 'traits-pick' }, el('p', { class: 'pick-h', id: 'device-h', text: COPY.make.device }), devices(), el('p', { class: 'pick-h', id: 'needs-h', text: COPY.make.disability }), needs()),
        el('div', { class: 'field' }, box, voice ? listening(create) : el('div', { class: 'row' },
          Speech && !pre.making ? micButton() : null,
          el('span', { class: 'grow' }),
          create)),
        pre.note ? el('p', { class: 'err below', role: 'alert', text: pre.note }) : null]),
  ];
  // Open, the modal is all there is: what's behind it can't be reached.
  if (!pre.modal) return parts;
  for (const part of parts) part.setAttribute('inert', '');
  return [...parts, appModal()];
}

/** How long each of the intro's lines shows, and how much longer the first stays still before the first change. */
const BEAT = 4000;
const LEAD = 2000;
/** When the intro's line and face `i` come in. */
const due = (i) => i && LEAD + i * BEAT;
/**
 * Before one is made, Create a persona's intro plays where its face will be: her faces cross-fade and each line
 * settles in letter by letter as the one before fades, then it stays on the last. The ring around the face fills
 * while each line holds, so it shows how long until the next. Every line is drawn at once, stacked,
 * and CSS plays each at its own delay, timed from when the screen first drew it, so a redraw carries on where it was;
 * with reduced motion only the last face and line show. The box's own label asks the same, so it is hidden from readers.
 */
function introHero() {
  const at = Date.now() - (pre.shown ??= Date.now());
  let last = 0;
  // Letters in words, so a narrow panel wraps a line between words.
  const lines = COPY.intro.map((text, i) => {
    let k = 0;
    const words = text.split(' ').flatMap((word, w) => [w ? ' ' : null, el('span', {}, [...word].map((ch) => {
      last = due(i) + 160 + (w + k++) * 16;
      return el('span', { text: ch, style: i ? `animation-delay:${last - at}ms` : undefined });
    }))]);
    return el('span', { style: `animation-delay:${due(i + 1) - at}ms` }, words);
  });
  // Four faces for COPY.intro's five lines: the fourth stays for the last two. panel.css's ring counts the same lines.
  const hero = el('div', { class: 'hero intro', 'aria-hidden': 'true', style: `--beat:${BEAT}ms;--lead:${LEAD}ms;--since:${at}ms` },
    el('span', { class: 'intro-pics' }, [1, 2, 3, 4].map((n, i) => el('img', { class: 'intro-pic', src: `intro/intro-${n}.webp`, alt: '', style: `animation-delay:${due(i) - at}ms` })), ring()),
    el('span', { class: 'intro-line' }, lines));
  // `left`: how long until the last line's last letter has settled (panel.css's intro-settle, 700ms).
  return { hero, left: last + 700 - at };
}

/** The intro over, the box below it is drawn again within reach, and takes the focus the screen opened with. */
let introWait = null;
function revealBox() {
  introWait = null;
  if (screen() !== 'make') return;
  render();
  if (!document.activeElement || document.activeElement === document.body) app.querySelector('textarea')?.focus();
}

/** Round the intro's face: a faint track, and a gold arc on it that grows round from the top while each line holds. */
function ring() {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('class', 'intro-ring');
  svg.setAttribute('viewBox', '0 0 170 170');
  for (const part of ['track', 'arc']) {
    const circle = document.createElementNS(SVG, 'circle');
    for (const [key, value] of [['class', part], ['cx', '85'], ['cy', '85'], ['r', '81'], ['pathLength', '100']]) circle.setAttribute(key, value);
    svg.append(circle);
  }
  return svg;
}

/** Above the box, every choice in sight: the persona's device, and one disability (picked again, it goes back to none). */
function devices() {
  return el('div', { class: 'seg', role: 'group', 'aria-labelledby': 'device-h' }, WIDTHS.map((device) => el('button', {
    type: 'button', 'data-act': `device-${device}`, 'aria-pressed': pre.device === device ? 'true' : 'false', disabled: pre.making,
    onclick: () => { pre.device = device; render(); },
  }, icon(device), COPY.home.widths[device])));
}
function needs() {
  const chosen = pre.disability;
  return el('div', { class: 'chips', role: 'group', 'aria-labelledby': 'needs-h' }, ['none', ...OPTIONS.disabilities].map((key) => [key, ...COPY.make.disabilities[key]]).map(([key, name, line]) => el('button', {
    type: 'button', 'data-act': `need-${key}`, 'aria-pressed': key === chosen ? 'true' : 'false', title: line || undefined, 'aria-describedby': line ? `need-${key}-line` : undefined, disabled: pre.making,
    onclick: () => { pre.disability = key === chosen ? 'none' : key; render(); },
    // What it means, read out after the name, and shown under the chips while it has keyboard focus: hidden from the
    // chip's own name, so that stays the word on it.
  }, icon(NEEDS[key]), name, line ? el('span', { id: `need-${key}-line`, class: 'need-line', 'aria-hidden': 'true', text: line }) : null)));
}
/** Under the persona made: its device and disability, small. */
const traits = () => el('p', { class: 'traits', 'data-device': pre.device, 'data-disability': pre.disability },
  el('span', {}, icon(pre.device), COPY.home.widths[pre.device]),
  pre.disability !== 'none' ? el('span', {}, icon(NEEDS[pre.disability]), COPY.make.disabilities[pre.disability][0]) : null);

/**
 * Faces in rows, the second centred under the first, + last where there is one. Six personas or fewer, larger (`roomy`):
 * one row up to four tiles, else two even rows (three and two, three and three, four and three). More: at most two rows of five; past ten tiles, still two rows, as one block that scrolls sideways (`wide`).
 */
const roomy = (people) => people <= 6;
const sized = (people) => (roomy(people) ? 48 : 44);
function grid(tiles, props, people) {
  const row = roomy(people) ? 4 : 5;
  // Six or fewer: one row while the tiles fit in four, else two rows as even as they go, the longer on top (5 tiles: 3 and 2).
  const first = roomy(people) ? (tiles.length <= row ? row : Math.ceil(tiles.length / 2)) : tiles.length <= row * 2 ? row : Math.ceil(tiles.length / 2);
  const rows = [tiles.slice(0, first), tiles.slice(first)].filter((each) => each.length);
  return el('div', { ...props, class: `cast scrolls${roomy(people) ? ' roomy' : tiles.length > row * 2 ? ' wide' : ''}` }, rows.map((each) => el('div', { class: 'cast-row' }, each)));
}

function cast() {
  // Their apps are asked for once at the limit, as only an app's personas would open the + then.
  if (ownFull() && pre.apps === undefined && !appsAsked && BUILD.account && !stubbed) { appsAsked = true; void loadApps(); }
  const full = ownFull() && !pre.apps?.length;
  const people = pre.personas?.length ?? 0;
  return grid([
    ...(pre.personas ?? []).map((each, i) => el('button', {
      type: 'button', class: i === pre.pick ? 'sel' : '', title: each.name, 'aria-label': each.name, 'aria-pressed': i === pre.pick ? 'true' : 'false', 'data-act': `pick-${i}`,
      onclick: () => { choose(i); pre.note = ''; render(); },
    }, face(each, sized(people)), el('span', { class: 'cast-name', text: each.name }))),
    // At the limit of their own with no app's personas to pick, the + stays (focusable, saying why) and does nothing.
    full ? el('button', { type: 'button', class: 'add', 'aria-disabled': 'true', 'aria-label': COPY.make.full(ownMax), 'data-tip': COPY.make.full(ownMax), 'data-act': 'make-persona', onclick: () => undefined }, el('span', { class: 'face' }, icon('plus')))
      : el('button', { type: 'button', class: 'add', 'aria-label': COPY.home.make, 'data-tip': COPY.home.make, 'data-act': 'make-persona', onclick: () => {
        Object.assign(pre, { screen: 'make', shown: undefined, made: null, note: '', modal: false, app: null, appPersonas: undefined, device: 'desktop', disability: 'none' });
        if (BUILD.account && !stubbed) void loadApps();
        render();
        app.querySelector('textarea')?.focus();
      } },
        el('span', { class: 'face' }, icon('plus'))),
  ], { role: 'group', 'aria-label': COPY.home.who }, people);
}

/** Personas (or History) that didn't load: sign in again when the sign-in is gone, else try again. */
function unloaded(why = pre.failed, retry = () => { pre.personas = undefined; render(); void loadPersonas(); }) {
  if (why !== 'signed-out') return button('retry', COPY.home.retry, 'gold', retry);
  const again = el('button', { class: 'btn btn-gold', type: 'button', 'data-act': 'sign-in', text: COPY.home.signIn, onclick: () => { void signIn(again); } });
  return again;
}

/** The account or its personas still coming: nothing of its own, under the mark (`wait`). */
const loading = () => [];

function home() {
  const person = picked();
  if (pre.personas === undefined) return loading();
  // Every account has personas, the six defaults at least: a list that came back empty is one that didn't load.
  if (!person) return [top(hereUrl, { tools: true, back: leaveJourneys, act: 'out-back' }), el('div', { class: 'mid' }, el('p', { class: 'act', text: COPY.home.failed }), unloaded())];
  const box = el('textarea', { class: 'text scrolls', 'data-act': 'task', rows: 3, maxlength: 2000, placeholder: voice ? COPY.voice.listening : COPY.home.ask(person.name), 'aria-label': COPY.home.ask(person.name), oninput: (event) => { pre.task = event.target.value; voice?.retype(pre.task); askEarly(); } });
  box.value = pre.task;
  const send = () => { hush(); pre.task = (box.value ?? pre.task).trim(); if (pre.task) void plan(); else box.focus(); };
  box.addEventListener('keydown', (event) => { if (event.key === 'Enter' && !event.shiftKey) { event.preventDefault(); send(); } });
  const [before, marked, after] = COPY.home.goal(person.name);
  return [
    top(hereUrl, { tools: true, back: leaveJourneys, act: 'out-back' }),
    // What to do first: the question, and an example of a task as if typed. Then who does it: the picked persona's
    // two lines (See more opens the rest) and the faces. The task box stays at the foot.
    // The gaps share the panel's spare height (panel.css): a short panel closes them first, a tall one opens them.
    el('div', { class: 'home-body' },
      el('div', { class: 'gap gap-top' }),
      el('div', { class: 'goal' },
        el('h2', { class: 'goal-q' }, before, el('em', { text: marked }), after),
        el('div', { class: 'example' }, el('span', { class: 'label', text: COPY.home.example }), el('p', { class: 'bubble', text: COPY.home.exampleTask }))),
      el('div', { class: 'gap gap-mid' }),
      el('div', { class: 'who' },
        el('p', { class: 'label ruled', text: COPY.home.pick }),
        whoAbout(person),
        el('div', { class: 'cast-wrap', hidden: pre.aboutOpen === true }, cast())),
      el('div', { class: 'gap gap-end' })),
    el('div', { class: 'box' },
      pre.note ? el('p', { class: 'err', role: 'alert', text: pre.note }) : null,
      // A copy Chrome won't update (loaded from the app's download): one quiet line when a newer one is out.
      updateLine(),
      // Screen on the left and Sees on the right, as tabs on the box's top edge.
      el('div', { class: 'tabs' }, widths(), sights()),
      el('div', { class: 'field' }, box,
        voice ? listening(button('send', COPY.home.send, 'gold', send)) : el('div', { class: 'row' },
          Speech ? micButton() : null,
          el('span', { class: 'grow' }),
          button('send', COPY.home.send, 'gold', send))),
    ),
  ];
}

/**
 * The picked persona in a line, their name in bold. A profile reads on from the name ("Milo uses…": the server writes
 * it without the name, "Uses…", or with it); a role follows a comma ("Maya, a 19-year-old…"). On the panel it is cut to
 * two lines, See more at the end of the second (`trimAbout`); opened, all of it with See less, and the faces fold away.
 */
const lowFirst = (text) => (/^[A-Z](?![A-Z])/.test(text) ? text[0].toLowerCase() + text.slice(1) : text);
function aboutWords(person) {
  const text = (person.about || person.role || '').trim();
  if (!text) return '';
  if (person.name && text.startsWith(person.name) && /^[\s,:]/.test(text.slice(person.name.length))) return text.slice(person.name.length);
  return person.about ? ` ${lowFirst(text)}` : `, ${lowFirst(text)}`;
}
function whoAbout(person) {
  const more = el('button', { type: 'button', class: 'more', 'data-act': 'about-more', 'aria-controls': 'who-about', 'aria-expanded': pre.aboutOpen ? 'true' : 'false', text: pre.aboutOpen ? COPY.home.less : COPY.home.more, onclick: () => { void foldAbout(); } });
  return el('p', { class: 'who-about', id: 'who-about', 'data-slug': person.slug, 'data-full': aboutWords(person) },
    el('b', { text: person.name }), el('span', { class: 'said', text: aboutWords(person) }), ' ', more);
}
/**
 * The two-line cut, made once the home is on the page (it needs the panel's width): the most words that leave
 * "… See more" on the second line, found by halving. All of it, and no button, when it fits in two; all of it with
 * See less when opened. Nothing to measure (no layout): all of it, the button as it is.
 */
function trimAbout() {
  const line = app.querySelector('.who-about');
  const said = line?.querySelector('.said');
  const more = line?.querySelector('.more');
  if (!said || !more) return;
  const full = line.getAttribute('data-full') ?? '';
  const height = () => line.getBoundingClientRect?.().height;
  const lineHeight = parseFloat(globalThis.getComputedStyle?.(line)?.lineHeight);
  more.hidden = false;
  said.textContent = full;
  if (!(lineHeight > 0) || typeof height() !== 'number') return;
  const lines = () => Math.round(height() / lineHeight);
  more.hidden = true;
  if (lines() <= 2) { if (pre.aboutOpen) { pre.aboutOpen = false; const faces = app.querySelector('.cast-wrap'); if (faces) faces.hidden = false; } return; }
  more.hidden = false;
  if (pre.aboutOpen) return;
  const words = full.split(' ');
  const cut = (n) => { said.textContent = `${words.slice(0, n).join(' ')}…`; };
  let low = 1;
  let high = words.length - 1;
  while (low < high) { const mid = Math.ceil((low + high) / 2); cut(mid); if (lines() <= 2) low = mid; else high = mid - 1; }
  cut(low);
}
/**
 * See more: the faces fade out, then fold away while the profile opens to its full height. See less: the profile
 * closes to two lines while the faces' room opens, then the faces fade back in. Instant where motion is reduced or
 * nothing animates; either way it ends on a redraw, so a redraw in the middle can't leave it half done.
 */
let folding = false;
/** Bumped by another pick (`choose`): a fold still under way then leaves the new persona's line alone. */
let foldRun = 0;
async function foldAbout() {
  if (folding) return;
  const line = app.querySelector('.who-about');
  const faces = app.querySelector('.cast-wrap');
  const opening = !pre.aboutOpen;
  if (still() || typeof line?.animate !== 'function' || typeof faces?.animate !== 'function') { pre.aboutOpen = opening; render(); app.querySelector('[data-act="about-more"]')?.focus(); return; }
  folding = true;
  const run = (foldRun += 1);
  const stale = () => run !== foldRun || !line.isConnected;
  // Held at the end (`fill`) until the redraw below, so nothing springs back for a frame.
  const fold = { duration: 360, easing: 'cubic-bezier(.2, 0, 0, 1)', fill: 'forwards' };
  const grow = (from, to) => line.animate([{ height: `${from}px`, overflow: 'hidden' }, { height: `${to}px`, overflow: 'hidden' }], fold).finished;
  try {
    if (opening) {
      // The two lines stay while the faces fade; only then does the rest of the profile open.
      await faces.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 160, easing: 'ease-out', fill: 'forwards' }).finished;
      if (stale()) return;
      const from = line.offsetHeight;
      pre.aboutOpen = true;
      trimAbout();
      line.querySelector('.more').textContent = COPY.home.less;
      const tall = faces.offsetHeight;
      await Promise.all([grow(from, line.offsetHeight), faces.animate([{ height: `${tall}px`, opacity: 0 }, { height: '0px', opacity: 0 }], fold).finished]);
    } else {
      const from = line.offsetHeight;
      pre.aboutOpen = false;
      trimAbout();
      const to = line.offsetHeight;
      line.querySelector('.more').textContent = COPY.home.more;
      faces.hidden = false;
      const tall = faces.offsetHeight;
      await Promise.all([grow(from, to), faces.animate([{ height: '0px', opacity: 0 }, { height: `${tall}px`, opacity: 0 }], fold).finished]);
      await faces.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 220, easing: 'ease-out' }).finished;
    }
  } catch { /* A redraw took the nodes away: the redraw below settles it. */ } finally {
    folding = false;
    if (!stale() && screen() === 'home') { render(); app.querySelector('[data-act="about-more"]')?.focus(); }
  }
}
// The cut follows the panel's width.
globalThis.addEventListener?.('resize', () => { if (screen() === 'home') trimAbout(); });

/** Reduced motion: the bars hold a still, gentle arch, and listening still shows. */
const still = () => globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches === true;
// Turned on or off while Create a persona's intro plays: the box under it follows at once (see maker).
globalThis.matchMedia?.('(prefers-reduced-motion: reduce)')?.addEventListener?.('change', () => { if (screen() === 'make') render(); });
const STILL = Array.from({ length: BARS }, (_, i) => 0.12 + 0.3 * Math.sin((Math.PI * i) / (BARS - 1)));

/** The mic: press to talk; while listening the same button, selected, stops it. */
const micButton = () => el('button', { class: 'mic', type: 'button', 'data-act': 'mic', 'aria-pressed': voice ? 'true' : 'false', title: voice ? COPY.voice.stop : COPY.voice.talk, 'aria-label': voice ? COPY.voice.stop : COPY.voice.talk, onclick: () => { void talk(); } }, icon('mic'));

/** While listening: the mic (selected), the waveform moving with the mic's level (flat dots when quiet), and the box's own button (`go`). */
function listening(go) {
  const levels = still() ? STILL : pre.levels ?? Array(BARS).fill(0);
  return el('div', { class: 'row voice-row' },
    micButton(),
    el('div', { class: 'wave', 'aria-hidden': true, 'data-still': still() ? 'yes' : undefined }, levels.map((level) => el('i', { style: `--l:${level.toFixed(3)}` }))),
    go);
}

/** New levels from the mic: the bars change in place, so the box keeps its words and the caret. */
function drawLevels(levels) {
  pre.levels = levels;
  const wave = app.querySelector('.wave');
  if (!wave) return;
  wave.querySelectorAll('i').forEach((bar, i) => bar.style?.setProperty('--l', levels[i].toFixed(3)));
}

/** The mic's level for the waveform, beside the recognition `heard`: nothing to read where motion is reduced. */
function startMeter(heard) {
  pre.levels = null;
  if (still() || !navigator.mediaDevices?.getUserMedia || !globalThis.AudioContext) return;
  void meter({ media: navigator.mediaDevices, Audio: globalThis.AudioContext, frame: (tick) => requestAnimationFrame(tick), cancel: (id) => cancelAnimationFrame(id), onLevels: drawLevels }).then((stop) => {
    if (!stop) return;
    // Listening ended while the stream was being opened.
    if (voice !== heard) { stop(); return; }
    metering = stop;
  });
}

function stopMeter() {
  const stop = metering;
  metering = null;
  pre.levels = null;
  stop?.();
}

/** Desktop, Tablet or Phone: the width the journey runs at, kept for next time. */
function widths() {
  return el('div', { class: 'widths', role: 'group', 'aria-label': COPY.home.width }, WIDTHS.map((width) => el('button', {
    type: 'button', 'data-act': `size-${width}`, 'aria-pressed': pre.width === width ? 'true' : 'false', 'data-tip': COPY.home.widths[width], 'aria-label': COPY.home.widths[width],
    onclick: () => { pre.width = width; ownWidth = width; void chrome.storage.local.set({ walkWidth: width }).catch(() => undefined); render(); },
  }, icon(width))));
}

/** Normal, blurry and low contrast, or colour-blind: how the persona sees the page on this journey alone; on hover, how common it is. */
function sights() {
  const facts = Object.fromEntries(Object.keys(SIGHTS).map((sees) => [sees, common(sees, picked())]));
  return el('div', { class: 'widths sights', role: 'group', 'aria-label': COPY.home.sight }, Object.entries(SIGHTS).map(([sees, look]) => el('button', {
    type: 'button', 'data-act': `sees-${sees}`, 'aria-pressed': pre.sees === sees ? 'true' : 'false', 'aria-label': COPY.home.sights[sees], 'aria-description': facts[sees],
    onclick: () => { pre.sees = sees; render(); },
  }, icon(look), el('span', { class: 'tip', 'aria-hidden': 'true' }, el('span', { class: 'tip-h', text: COPY.home.sights[sees] }), el('span', { class: 'tip-fact', text: facts[sees] })))));
}
/** The Sees figures again, in place, for a card whose profile came after it was drawn (`waitForFaces`). */
function retip() {
  for (const sees of Object.keys(SIGHTS)) {
    const button = app.querySelector(`[data-act="sees-${sees}"]`);
    const fact = button?.querySelector('.tip-fact');
    if (!fact) continue;
    fact.textContent = common(sees, picked());
    button.setAttribute('aria-description', fact.textContent);
  }
}

/**
 * The mic: press to talk, press again to stop. Without the microphone yet, its own page asks for it in a tab (a side
 * panel can't show Chrome's prompt), and listening starts once it is given.
 */
async function talk() {
  if (voice) { voice.stop(); return; }
  // One press at a time: a double press (or a held Enter) must not start two listeners, or open two mic tabs.
  if (asking) return;
  asking = true;
  const at = screen();
  const mic = await navigator.permissions.query({ name: 'microphone' }).catch(() => null);
  if (!mic || mic.state === 'granted') { asking = false; hear(); return; }
  const blocked = () => { pre.note = COPY.voice['not-allowed']; render(); };
  if (mic.state === 'denied') blocked();
  // Until it is given: a refusal says so, and an Allow later (on the page, or in Chrome's settings) starts listening.
  mic.onchange = () => {
    if (mic.state === 'denied') blocked();
    if (mic.state !== 'granted') return;
    mic.onchange = null;
    asking = false;
    if (screen() === at && !voice) hear();
  };
  // The mic page opens once per press; it shows the blocked state and Chrome's settings itself.
  void chrome.tabs.create({ url: chrome.runtime.getURL('walks/mic/mic.html'), active: true, ...(here ? { openerTabId: here } : {}) })
    .catch(() => undefined)
    .finally(() => { setTimeout(() => { asking = false; }, 1500); });
}

/** Listens once: the words go into this screen's box as they come, after what is there, and stay there to edit until Send or Create. */
function hear() {
  pre.note = '';
  let ended = false;
  const at = screen();
  const [words, most] = VOICE_BOXES[at];
  const heard = listen(Speech, {
    base: pre[words],
    lang: navigator.language || 'en-US',
    // The box holds what typing can: a longer talk stops there and says so, rather than going on unseen.
    onText: (text, settled) => {
      pre[words] = text.slice(0, most);
      if (words === 'task') askEarly();
      const box = app.querySelector('textarea.text');
      // The newest words in view: a long talk outgrows the box.
      if (box) { box.value = pre[words]; box.scrollTop = box.scrollHeight; fade(box); }
      // Only on final words: an interim guess can run long and then shrink.
      if (text.length > most && settled && voice) { pre.note = COPY.voice.full; voice.stop(); }
    },
    onEnd: (error) => { ended = true; voice = null; stopMeter(); if (error) pre.note = COPY.voice[error] ?? COPY.voice.failed; render(); },
  });
  // A recognizer that failed to start has already ended: keep no dead handle, or the button stays pressed.
  if (!ended) { voice = heard; voiceAt = at; startMeter(heard); }
  render();
}

/** A task box whose words run past an edge fades there (`data-fade`: `top`, `bottom`, both or none), rather than looking cut off. */
function fade(box) {
  const top = box.scrollTop > 1;
  const bottom = box.scrollTop + box.clientHeight < box.scrollHeight - 1;
  box.setAttribute('data-fade', [top && 'top', bottom && 'bottom'].filter(Boolean).join(' '));
}

/** Ends listening at once, keeping the words so far: on Send, and when the panel leaves the box. */
function hush() {
  const was = voice;
  voice = null;
  stopMeter();
  was?.drop();
}

const WHY = COPY.why;

/**
 * The plan asked for while the person pauses writing, before they send it, so the walk usually has its plan ready
 * (REN-2190: the plan is one model call of about 4 s). Keyed by who walks, the words, the tab, its address and the width;
 * Send takes it only when all are still the same (a tab gone to another page asks again), else asks again. One the person never sends is dropped here, unsaid. At most
 * one is asked at a time and {@link EARLY_MAX} between sends: each spends one of the person's plans an hour.
 */
const EARLY_PAUSE_MS = 1200;
const EARLY_MIN = 12;
const EARLY_MAX = 3;
let early = null;
let earlyTimer = null;
let earlyAsked = 0;
const planKey = (person, task) => JSON.stringify([refOf(person), task.trim(), here, hereUrl, pre.width]);
const askPlan = (person, task, isEarly) => chrome.runtime.sendMessage({ account: 'plan', persona: refOf(person), task, tabId: here, device: pre.width, ...(isEarly ? { early: true } : {}) }).catch(() => null);
function askEarly() {
  clearTimeout(earlyTimer);
  earlyTimer = setTimeout(() => {
    const person = picked();
    const task = pre.task.trim();
    // The screen shown, not the home's own state: a walk started elsewhere shows over a home still at 'home'.
    if (!person || screen() !== 'home' || task.length < EARLY_MIN || earlyAsked >= EARLY_MAX || early?.pending) return;
    const key = planKey(person, task);
    if (early?.key === key) return;
    earlyAsked += 1;
    const asked = { key, pending: true, answer: askPlan(person, task, true) };
    // Words changed while this one was asked: the newest are asked once it answers, within the same limits.
    asked.answer.finally(() => { asked.pending = false; const now = picked(); if (early === asked && now && planKey(now, pre.task) !== asked.key) askEarly(); });
    early = asked;
  }, EARLY_PAUSE_MS);
}

/** Send: the person's task becomes the persona's short plan, the one already asked for when it is still the one wanted. */
/** Counts the plans asked for: Back while one comes, then Start again, and only the newest answer is drawn. */
let planTurn = 0;
async function plan() {
  const person = picked();
  const turn = ++planTurn;
  pre.screen = 'planning';
  pre.note = '';
  render();
  clearTimeout(earlyTimer);
  const ready = early?.key === planKey(person, pre.task) ? early.answer : null;
  early = null;
  earlyAsked = 0;
  const first = ready ? await ready : null;
  // Gone back meanwhile: asking again would spend another of the person's plans.
  if (pre.screen !== 'planning' || turn !== planTurn) return;
  const answer = first?.ok ? first : await askPlan(person, pre.task, false);
  if (pre.screen !== 'planning' || turn !== planTurn) return;
  // `runAt`: the width this walk will run at, which is Desktop where the server's word on widths was never heard.
  if (answer?.ok) { pre.plan = answer.plan; pre.runAt = WIDTHS.includes(answer.width) ? answer.width : pre.width; pre.screen = 'plan'; } else { pre.note = WHY[answer?.why] ?? COPY.why.failed; pre.screen = 'home'; }
  render();
}

/** Start walk: the approved plan goes with the walk, which then asks nothing mid-way. */
async function go(start) {
  const person = picked();
  start.disabled = true;
  walker = { name: person.name, face: person.face ?? null };
  ended = false;
  const answer = await chrome.runtime.sendMessage({ account: 'walk', persona: refOf(person), task: pre.task, tabId: here, plan: pre.plan.id, walker, device: pre.runAt ?? pre.width, sees: pre.sees }).catch(() => null);
  // How the persona sees was for this journey alone: the next starts from the card again.
  if (answer?.ok) { pre.screen = 'home'; pre.task = ''; pre.plan = null; choose(pre.pick); return; }
  pre.note = WHY[answer?.why] ?? COPY.why.failed;
  // A plan the server no longer takes (expired, or for another task or site): back to the box, to send again.
  if (answer?.why === 'plan') { pre.screen = 'home'; pre.plan = null; }
  render();
}

function planning() {
  const person = picked();
  return [top(hereUrl, { back: () => goHome() }), el('div', { class: 'mid' }, face(person, 112, 'curious', 'is-thinking'), el('p', { class: 'act', text: COPY.plan.reading(person.name) }), el('q', { class: 'task', text: pre.task }), el('span', { class: 'dots' }, el('i'), el('i'), el('i')))];
}

function planned() {
  const person = picked();
  const start = el('button', { class: 'btn btn-gold', type: 'button', 'data-act': 'start', text: COPY.plan.start, onclick: () => { void go(start); } });
  return [
    top(),
    el('div', { class: 'plan-head' }, face(person, 84, 'confident'), el('h2', { class: 'hd', text: COPY.plan.title(person.name) })),
    el('q', { class: 'task', text: pre.task }),
    COPY.plan.at[pre.width] ? el('p', { class: 'task at', 'data-width': pre.runAt ?? pre.width }, icon(pre.runAt ?? pre.width), pre.runAt === 'desktop' ? COPY.plan.atDesktop : COPY.plan.at[pre.width]) : null,
    pre.sees !== 'normal' ? el('p', { class: 'task at', 'data-sees': pre.sees }, icon(SIGHTS[pre.sees]), COPY.home.sees[pre.sees]) : null,
    el('ul', { class: 'plan' }, pre.plan.steps.map((line) => el('li', { class: line.risky ? 'risky' : '', 'data-risky': line.risky ? 'yes' : undefined, 'data-kind': line.risky ? line.kind : undefined }, el('i', { text: line.risky ? '!' : '' }), el('span', {}, line.text, line.risky ? el('small', { class: 'undone', text: COPY.plan.undone(line.kind) }) : null)))),
    el('span', { class: 'grow' }),
    pre.note ? el('p', { class: 'err', role: 'alert', text: pre.note }) : null,
    pre.plan.risky ? el('p', { class: 'confirm', 'data-confirm': true }, el('i', { text: '!' }), COPY.plan.risky) : null,
    el('div', { class: 'pair' }, button('edit', COPY.plan.edit, 'sec', () => { pre.screen = 'home'; pre.plan = null; pre.note = ''; render(); app.querySelector('textarea')?.focus(); }), start),
  ];
}

/* ------------------------------ a walk under way ------------------------------ */

const moodOf = (step) => step?.mood ?? (step?.issue ? 'confused' : step ? 'curious' : 'neutral');

/** A question a walk from the terminal still asks: nothing is done until Yes. A planned walk asks none. */
function question() {
  if (!view.ask) return null;
  if (view.ask.kind === 'site') {
    return el('div', { class: 'ask', role: 'alertdialog', 'aria-label': COPY.ask.site(name(), view.ask.what), 'data-kind': 'site' },
      el('p', { class: 'ask-what', text: COPY.ask.site(name(), view.ask.what) }),
      el('div', { class: 'pair' }, button('once', COPY.ask.once), button('always', COPY.ask.always, 'gold')),
      button('no', COPY.ask.notNow, 'ghost'), timeLeft(view.ask.until));
  }
  const line = view.ask.kind === 'go' ? COPY.ask.go(name(), view.ask.what) : view.ask.what;
  return el('div', { class: 'ask', role: 'alertdialog', 'aria-label': COPY.ask.title, 'data-kind': view.ask.kind },
    el('p', { class: 'ask-what', text: line }),
    view.ask.kind === 'go' ? null : el('p', { class: 'undone', text: COPY.plan.undone(view.ask.kind) }),
    el('div', { class: 'pair' }, button('no', COPY.ask.no), button('yes', COPY.ask.yes, 'gold')),
    timeLeft(view.ask.until),
  );
}
/** The time left until `until`, from the deadline the server or the walk set; nothing without one, or once it's past. */
const timeLeft = (until) => (Number.isFinite(until) && until > Date.now() ? el('p', { class: 'ask-left', 'data-act': 'ask-left', text: COPY.ask.left(until - Date.now()) }) : null);
/** While a question or a sign-in with a deadline stands, the panel draws again every so often so its time left counts down. */
let askTick = null;
const tickAsk = () => { if (askTick === null && (Number.isFinite(view.ask?.until) || Number.isFinite(view.heldUntil))) askTick = setTimeout(() => { askTick = null; render(); }, 15_000); };

/** A walk that paused itself (a sign-in) or was held goes on only by the person's word. */
function held() {
  // Why the last Continue or Hand back was refused, said once under the pause's own line (`pre.refused`).
  const why = (go) => (Object.hasOwn(COPY.refused, pre.refused ?? '') ? el('p', { class: 'status', role: 'status', 'data-refused': pre.refused, text: COPY.refused[pre.refused](go) }) : null);
  if (view.state === 'paused') {
    const go = view.held === 'sign-in' ? COPY.controls.signedIn : COPY.controls.resume;
    return el('div', { class: 'held' }, el('p', { class: 'status', role: 'status', text: view.held === 'sign-in' ? (view.pictured ? COPY.signInPictured : COPY.signIn) : COPY.paused.line(name()) }),
      view.withheld ? el('p', { class: 'status', role: 'status', 'data-hint': 'stop-and-restart', text: COPY.signInHeld }) : null,
      why(go), button('resume', go, 'gold'), view.held === 'sign-in' ? timeLeft(view.heldUntil) : null);
  }
  if (view.state === 'takeover') return el('div', { class: 'held' }, el('p', { class: 'status', role: 'status', text: COPY.takeover.line(name()) }), why(COPY.controls.handback), button('handback', COPY.controls.handback, 'gold'));
  return null;
}

/** The last two tries did nothing, one of them more than a scroll (a page that fits the window scrolls nowhere, and is no issue). */
const looksStuck = () => view.steps.length > 1 && view.steps.slice(-2).every((step) => step.missed) && view.steps.slice(-2).some((step) => step.issue);

function walkingScreen() {
  const stuck = looksStuck();
  const steps = [...view.steps].reverse();
  const compactPrompt = sitePrompt && view.ask?.kind === 'site';
  const avatarSize = compactPrompt ? 76 : 112;
  return [
    compactPrompt ? null : top(view.site ?? hereUrl),
    el('div', { class: stuck ? 'walk-head is-stuck' : 'walk-head' }, view.agent ? agentFace(walking(), avatarSize) : face(walking(), avatarSize, stuck ? 'frustrated' : moodOf(view.steps.at(-1))), el('h2', { class: 'hd', role: 'status', text: !view.agent ? (stuck ? COPY.walking.stuck : COPY.walking.line)(name()) : view.state === 'waiting' ? COPY.yourAgent.wants(name()) : COPY.yourAgent.line(name()) })),
    question(),
    compactPrompt ? null : held(),
    compactPrompt ? null : steps.length > 0 ? el('ol', { class: 'sofar scrolls' }, steps.map((step, i) => el('li', { class: i === 0 ? 'now' : '', 'data-n': step.n, 'data-issue': step.issue ? 'yes' : undefined, 'data-missed': step.missed ? 'yes' : undefined },
      el('span', { class: 'n', text: String(step.n) }),
      el('span', { class: 't' }, i === 0 ? el('b', { text: step.did }) : step.did, i === 0 && step.said ? el('q', { text: step.said }) : null),
      step.missed ? el('span', { class: 'missed', text: COPY.walking.missed }) : null))) : view.agent && view.state === 'waiting' ? null : el('p', { class: 'task', text: view.agent ? COPY.yourAgent.first(name()) : COPY.walking.first(name()) }),
    compactPrompt ? null : el('span', { class: 'grow' }),
    compactPrompt ? null : el('div', { class: 'bar' }, el('button', { type: 'button', 'data-act': 'stop', onclick: () => act('stop') }, COPY.controls.stop)),
  ];
}

/* The steps list stays one list from drawing to drawing (`keepSteps`), so a new step eases in at the top, the rows
   below slide down to make room, and the gold card fades from the old step (FLIP: where each row was, where it is
   now, then the difference undone). Transform and opacity only; none with reduced motion. */
const STEP_MS = 240;
/** The steps list's animations under way: cancelled by the next drawing, whichever screen it is. */
let stepMoves = [];
const isSteps = (node) => typeof node?.className === 'string' && node.className.split(' ').includes('sofar');

/** The rows drawn into the list shown: a step already there keeps its row (its class and words brought up to date). */
function keepSteps(list, drawn) {
  const had = new Map([...list.children].map((row) => [row.getAttribute('data-n'), row]));
  list.replaceChildren(...[...drawn.children].map((row) => {
    const kept = had.get(row.getAttribute('data-n'));
    if (!kept) return row;
    kept.className = row.className;
    for (const mark of ['data-issue', 'data-missed']) {
      if (row.getAttribute(mark)) kept.setAttribute(mark, 'yes');
      else kept.removeAttribute(mark);
    }
    kept.replaceChildren(...row.children);
    return kept;
  }));
  return list;
}

/** Where each row of the list is, and which one is the current step, before it changes. */
const placed = (list) => typeof list.getBoundingClientRect === 'function'
  ? { tops: new Map([...list.children].map((row) => [row, row.getBoundingClientRect().top])), now: [...list.children].find((row) => row.className === 'now') }
  : null;

/** Once a step was added: the new row comes in, the others move from where they were, the old current step's card fades. */
function ease(list, was) {
  if (!was || still() || typeof list.animate !== 'function' || list.children.length <= was.tops.size) return;
  const timing = { duration: STEP_MS, easing: getComputedStyle(document.documentElement).getPropertyValue('--ease').trim() || 'ease-out' };
  for (const row of list.children) {
    const top = was.tops.get(row);
    if (top === undefined) stepMoves.push(row.animate([{ opacity: 0, transform: 'translateY(-8px)' }, { opacity: 1, transform: 'none' }], timing));
    else {
      const by = top - row.getBoundingClientRect().top;
      if (Math.abs(by) > 0.5) stepMoves.push(row.animate([{ transform: `translateY(${by}px)` }, { transform: 'none' }], timing));
    }
  }
  if (was.now && was.now.className !== 'now') {
    stepMoves.push(was.now.animate([{ opacity: 1 }, { opacity: 0 }], { ...timing, pseudoElement: '::before' }));
    const words = was.now.querySelector('.t');
    if (words) stepMoves.push(words.animate([{ opacity: 0.3 }, { opacity: 1 }], timing));
  }
}

/* ------------------------------ the end ------------------------------ */

/**
 * What the walk found: once its review settled, the count every door says (`pre.settled`); else the server's issues once
 * it finished (never why it stopped); else the issues its steps showed.
 */
const found = () => (view.outcome ? pre.settled?.issues ?? view.outcome.issues.length : view.steps.filter((step) => step.issue).length);

/**
 * The server says nothing to the panel after `finish`, and the review that may change the count lands after it. So the
 * journey's one History row (by its id) is read again, less often as it goes, until it no longer says it is on the way,
 * for about as long as a review may take; then the end says that count and ending. Never on a stand-in.
 */
const SETTLE_AFTER_S = [3, 10, 20, 30, 60, 60, 60, 60, 60, 60];
let settling = null;
/** The server said how it went, a journey it ended early (held too long) included. */
const hasOutcome = () => (view.state === 'done' || view.state === 'failed') && Boolean(view.outcome);
async function settleEnd() {
  if (stubbed || !hasOutcome()) return;
  const id = (await chrome.storage.session.get('handoff').catch(() => ({}))).handoff?.outing;
  if (typeof id !== 'string' || settling === id) return;
  settling = id;
  const still = () => settling === id && hasOutcome() && !ended;
  for (const wait of SETTLE_AFTER_S) {
    await new Promise((done) => { setTimeout(done, wait * 1000); });
    if (!still()) return;
    const answer = await chrome.runtime.sendMessage({ account: 'journeys', id }).catch(() => null);
    const row = answer?.ok ? answer.journeys.find((one) => one.id === id) : null;
    if (!still()) return;
    if (row && row.outcome !== 'running') { pre.settled = { issues: row.issues, ending: row.ending }; if (screen() === 'end') render(); return; }
  }
}
const resultsUrl = () => view.outcome?.replayUrl ?? walkUrl;

/**
 * The end screen's face: got through is delighted; got through with friction is calm (confident), never the frown
 * that reads as a crash; got partway or out of time is confused. No verdict (no boolean `finished`) is no mood.
 */
const ENDING_MOOD = { through: 'delighted', friction: 'confident', stuck: 'frustrated' };
function mood(state) {
  if (state === 'failed') return 'confused';
  const ending = state === 'done' ? verdict() : null;
  return ending ? (ENDING_MOOD[ending] ?? 'confused') : 'neutral';
}

/** The end screen's line for each ending the server sends (view.js `ENDINGS`): a No says itself on the line below. */
const ENDED = { through: 'through', friction: 'friction', partway: 'partway', stuck: 'stuck', 'said-no': 'partway', 'out-of-time': 'outOfTime' };

/**
 * A finished walk's outcome: the server's ending when it sends one, else as the web names it: through, friction or
 * partway (out of time, where its time limit ended it); null with no verdict.
 */
function verdict() {
  // Once its review settled, that ending; one without (an older server) is worked out from the settled count.
  const ending = pre.settled ? pre.settled.ending : view.outcome?.ending;
  if (ENDED[ending]) return ENDED[ending];
  const finished = view.outcome?.finished;
  if (typeof finished !== 'boolean') return null;
  return !finished ? (view.outcome.outOfTime ? 'outOfTime' : 'partway') : found() ? 'friction' : 'through';
}

/** Why it broke, or why nothing worked, and what to do, in the error's colours; the Claude artifact it was in stands out. */
const stuckBox = (why, lines) => el('div', { class: 'stuck', role: 'alert' }, icon('warn'), el('div', {}, el('b', { text: why }), ...lines.filter(Boolean).map((text) => (!text.includes('Claude artifact') ? el('p', { text })
  : el('p', {}, text.split(/(Claude artifact)/).map((part) => el(part === 'Claude artifact' ? 'mark' : 'span', { text: part })))))));

function end() {
  const state = view.state;
  const n = found();
  // An account with no app page to open (the store reviewer, signed in to the extension alone): what it found is listed
  // here instead of a link to a page that would ask it to sign in.
  const noApp = account?.noApp === true;
  const link = noApp ? null : resultsUrl();
  // Why it stopped leads the list, as it was said; it is never counted among the issues.
  const ranInto = view.outcome ? [view.outcome.stop, ...view.outcome.issues].filter(Boolean) : [];
  const listed = noApp && ranInto.length
    ? el('ol', { class: 'end-issues', 'aria-label': COPY.end.issues(name()) }, ranInto.map((issue) => el('li', {}, el('b', { text: issue.what }), issue.said ? el('span', { text: ` ${issue.said}` }) : null)))
    : null;
  const reason = state === 'failed' ? view.failure?.reason ?? 'connection' : null;
  const [why, ...more] = reason ? (typeof COPY.failed[reason] === 'function' ? COPY.failed[reason](view.site, name()) : COPY.failed[reason])?.split('\n') ?? [] : [];
  // The first deed the person said No to (a walk with no plan): the walk's page says it in these words. `held` is not a No.
  const saidNo = view.outcome && !view.outcome.finished ? view.steps.find((step) => step.refused === 'no')?.n : undefined;
  const head = state === 'done' ? COPY.end[verdict() ?? 'done'](name()) : state === 'stopped' ? COPY.end.stopped(name()) : COPY.end.failed;
  const stuck = state === 'done' && verdict() === 'stuck';
  // With no way on, the persona's own words for leaving.
  const held = stuck ? view.outcome.stuck : null;
  const box = more.length ? stuckBox(why, more) : held?.why ? stuckBox(held.why, [held.fix || (view.outcome.stop?.what ?? '').replace(/^Left: /, '')]) : null;
  const label = n > 0 ? COPY.end.found(name(), n) : COPY.end.see(name());
  // No results page to open (a walk from the terminal that ended early): the way home instead.
  const results = link ? el('button', { class: 'btn btn-gold btn-big', type: 'button', 'data-act': 'results', 'data-issues': String(n),
    onclick: () => { void chrome.tabs.create({ url: link, active: true }).catch(() => undefined); ended = true; render(); } },
  el('span', { class: 'big-t' }, el('b', { text: label }), n > 0 && state === 'stopped' ? el('small', { text: COPY.end.beforeStop }) : null), icon('out'))
    : button('home', COPY.end.home, 'sec full', () => { ended = true; render(); });
  return [
    // The way back to the home, in the top row as on every other screen; the results stay one press away below.
    top(view.site ?? hereUrl, { back: () => { ended = true; render(); } }),
    el('div', { class: `end${more.length || stuck ? ' is-stuck' : state === 'done' ? '' : ' is-still'}` },
      face(walking(), 132, mood(state)),
      el('h2', { class: 'hd', role: 'status', text: head }),
      box ?? (why ? el('p', { class: 'err', role: 'alert', text: why }) : saidNo ? el('p', { class: 'line task', text: COPY.end.saidNo(name(), saidNo) }) : view.workflow?.goal ? el('q', { class: 'task', text: view.workflow.goal }) : null),
      // What it left typed: the tab is the person's now, and the page may save that text on its own (8 Dec ruling).
      view.left?.length ? el('p', { class: 'line task', 'data-left': '', text: COPY.end.leftTyped(name(), view.left, view.leftMore === true) }) : null,
      Object.hasOwn(COPY.end.kept, view.kept ?? '') ? el('p', { class: 'line task', 'data-kept': '', text: COPY.end.kept[view.kept](name()) }) : null,
      listed),
    el('span', { class: 'grow' }),
    // Chrome dropped it: the same task again, or the support form over the journey's page; with no page, the way home.
    reason === 'walk-paused' ? el('div', { class: 'pair' },
      button('again', COPY.end.again, 'sec', () => { pre.task = view.workflow?.goal ?? ''; pre.screen = 'home'; ended = true; render(); }),
      link ? button('write', COPY.end.write, 'sec', () => { void chrome.tabs.create({ url: `${link}#support`, active: true }).catch(() => undefined); }) : results) : null,
    reason === 'walk-paused' && !link ? null : results,
  ];
}

/* ------------------------------ history ------------------------------ */

/**
 * Every journey this person started (from here, the terminal or an agent), newest first, as the account worker reads
 * them; undefined while they come, null when they couldn't be read. A stand-in keeps its own list (stub.js `HISTORY`).
 */
const historyItems = () => pre.history;
let historyLoad = null;
/** `quiet`: asked again under a list already shown, which stays as it is unless the new one comes. */
function loadHistory(quiet = false) {
  if (stubbed) return null;
  // Asked once at a time: a second press while it comes waits on the same answer.
  historyLoad ??= (async () => {
    if (!quiet) pre.history = undefined;
    const answer = await chrome.runtime.sendMessage({ account: 'journeys' }).catch(() => null);
    if (quiet && !answer?.ok) return;
    pre.history = answer?.ok ? answer.journeys : null;
    pre.historyWhy = answer?.ok ? null : answer?.why ?? null;
    if (screen() === 'history') render();
  })().finally(() => { historyLoad = null; });
  return historyLoad;
}

/**
 * A journey in this browser just ended (started here, from the terminal or by an agent) while History was open: its
 * row is asked for again, and again a few times while one still says it is on the way (the server may not have its
 * result yet).
 */
const HISTORY_AGAIN_MS = 3000;
async function historyAfterWalk(tries = 4) {
  if (pre.screen !== 'history') return;
  // One already on its way was asked before the end, so can't have it: waited out, then asked again.
  if (historyLoad) await historyLoad;
  if (pre.screen !== 'history') return;
  await loadHistory(true);
  if (tries > 1 && pre.screen === 'history' && pre.history?.some((one) => one.outcome === 'running')) setTimeout(() => { void historyAfterWalk(tries - 1); }, HISTORY_AGAIN_MS);
}

/** A list in named groups (Your journeys, Your personas): each group's rows in one card, under its name. */
const groups = (...each) => el('div', { class: 'groups scrolls' }, each.filter(([, rows]) => rows.length).map(([name, rows]) => [group(name), el('ul', { class: 'hist', 'aria-label': name }, rows)]).flat());

/** History: every journey as a row (who, the task, how it ended, and when); a row opens its page in a new tab. */
function history() {
  const items = historyItems();
  const head = [top(hereUrl, { back: () => goHome() }), el('h2', { class: 'hd hist-hd', text: COPY.history.title })];
  if (items === undefined) return [...head, el('div', { class: 'mid' }, dots())];
  // Not read is not none: said as the home says personas that didn't load, and asked again.
  if (items === null) return [...head, el('div', { class: 'mid' }, el('p', { class: 'act', text: COPY.history.failed }), unloaded(pre.historyWhy, () => { void loadHistory(); render(); }))];
  if (!items.length) {
    const none = el('div', { class: 'mid none' }, el('h3', { text: COPY.history.none }), el('p', { text: COPY.history.noneHow }), button('start-one', COPY.out.start, 'gold', () => goHome()));
    none.insertAdjacentHTML?.('afterbegin', NO_JOURNEYS);
    return [...head, none];
  }
  // With no app page to open (the store reviewer), a row says how the journey went and opens nothing.
  const noApp = account?.noApp === true;
  const row = (one, i) => el('li', {},
    el(noApp ? 'div' : 'button', { ...(noApp ? {} : { type: 'button', onclick: () => { void chrome.tabs.create({ url: one.url, active: true }).catch(() => undefined); } }), class: 'hist-row', 'data-act': `journey-${i}`, 'data-outcome': one.outcome, 'data-ending': one.ending ?? undefined },
    face(one.persona, 40),
    el('span', { class: 'hist-t' },
      el('span', { class: 'hist-task', text: one.task }),
      el('span', { class: 'hist-foot' },
        el('span', { class: 'hist-end', text: (one.ending ? COPY.history.ending[one.ending] : COPY.history.ended[one.outcome])(one.persona.name, one.issues) }),
        one.repo ? el('span', { class: 'hist-repo', text: one.repo }) : null,
        one.reviewIncomplete ? el('span', { class: 'hist-note', 'data-review': 'incomplete', text: COPY.history.reviewIncomplete }) : null,
        el('span', { class: 'hist-when', text: COPY.history.when(one.at) }))),
    noApp ? null : icon('out')));
  const rows = items.map(row);
  const recent = (_, i) => Date.now() - items[i].at < 86_400_000;
  return [...head, groups([COPY.history.recent, rows.filter(recent)], [COPY.history.earlier, rows.filter((each, i) => !recent(each, i))])];
}

/* ------------------------------ your personas ------------------------------ */

/**
 * Your personas, from the cog: the person's own (each with Remove) then the six everyone has, as the server lists them
 * with no page (undefined while they come, null when they couldn't be read). `sure`: the slug whose row asks "Are you
 * sure?"; `removing` while its Yes is out. A stand-in lists its own personas.
 */
const ownAndDefaults = (list) => [...list.filter((each) => each.mine && each.slug), ...list.filter((each) => each.default)];
function openYours() {
  if (screen() === 'end') ended = true;
  Object.assign(pre, { menu: false, screen: 'personas', sure: null, removing: false, yoursNote: '' });
  void loadYours();
  render();
  app.querySelector('[data-act="back"]')?.focus();
}
async function loadYours() {
  if (stubbed) { pre.yours = ownAndDefaults(pre.personas ?? []); return; }
  pre.yours = undefined;
  const answer = await chrome.runtime.sendMessage({ account: 'personas' }).catch(() => null);
  pre.yours = answer?.ok ? ownAndDefaults(answer.personas) : null;
  pre.yoursWhy = answer?.ok ? null : answer?.why ?? null;
  if (screen() !== 'personas') return;
  render();
  if (!faceWait) { facesWaited = false; waitForFaces(); }
}

/** Remove: that row asks "Are you sure?", focus on No. */
function ask(slug) {
  Object.assign(pre, { sure: slug, yoursNote: '' });
  render();
  app.querySelector('[data-act="sure-no"]')?.focus();
}
/** No (or Escape): the row as it was, focus back on its Remove. */
function keep(slug) {
  if (pre.sure !== slug || pre.removing) return;
  pre.sure = null;
  render();
  app.querySelector(`[data-act="remove-${slug}"]`)?.focus();
}
/** Yes: the persona goes, from here and from the home's grid; focus on the next Remove, else Back. Journeys stay. */
async function removeMine(person) {
  if (pre.removing) return;
  pre.removing = true;
  render();
  const answer = stubbed ? { ok: true } : await chrome.runtime.sendMessage({ account: 'remove', slug: person.slug }).catch(() => null);
  Object.assign(pre, { removing: false, sure: null });
  if (!answer?.ok) {
    pre.yoursNote = COPY.yours.unremoved(person.name);
    render();
    app.querySelector(`[data-act="remove-${person.slug}"]`)?.focus();
    return;
  }
  const gone = (each) => each?.mine && each.slug === person.slug;
  const at = pre.yours?.findIndex(gone) ?? -1;
  pre.yours = pre.yours?.filter((each) => !gone(each)) ?? pre.yours;
  if (gone(pre.made)) pre.made = null;
  if (pre.personas) {
    const was = picked();
    pre.personas = pre.personas.filter((each) => !gone(each));
    const still = was && !gone(was) ? pre.personas.indexOf(was) : -1;
    if (still >= 0) pre.pick = still; else choose(0);
  }
  render();
  const mine = (pre.yours ?? []).filter((each) => each.mine);
  const next = mine[Math.min(Math.max(at, 0), mine.length - 1)];
  app.querySelector(next ? `[data-act="remove-${next.slug}"]` : '[data-act="back"]')?.focus();
}

/** A row: the face, name and role, then Remove on their own; asking, only the question with No and Yes. */
function yourRow(person) {
  const sure = pre.sure === person.slug;
  const end = sure
    ? [el('button', { class: 'btn btn-sec sm', type: 'button', 'data-act': 'sure-no', disabled: pre.removing, text: COPY.ask.no, onclick: () => keep(person.slug) }),
      el('button', { class: 'btn btn-gold sm', type: 'button', 'data-act': 'sure-yes', disabled: pre.removing, text: COPY.ask.yes, onclick: () => { void removeMine(person); } })]
    : person.mine ? [el('button', { class: 'btn sm', type: 'button', 'data-act': `remove-${person.slug}`, 'aria-label': COPY.yours.removeOne(person.name), text: COPY.yours.remove, onclick: () => ask(person.slug) })]
      : null;
  return el('li', { class: 'yours-row', 'data-slug': person.slug, 'data-state': sure ? 'sure' : person.mine ? 'mine' : 'default',
    onkeydown: sure ? (event) => { if (event.key === 'Escape') { event.stopPropagation?.(); keep(person.slug); } } : undefined },
  sure ? null : face(person, 40),
  sure ? el('span', { class: 'hist-t' }, el('span', { class: 'hist-task', role: 'alert', text: COPY.ask.title }))
    : el('span', { class: 'hist-t' }, el('span', { class: 'hist-task', text: person.name }), person.role ? el('span', { class: 'where', title: person.role, text: person.role }) : null),
  sure ? end : end && el('span', { class: 'yours-end' }, end));
}

function yours() {
  const list = pre.yours;
  const head = [top(hereUrl, { back: () => goHome() }), el('h2', { class: 'hd hist-hd', text: COPY.yours.title })];
  if (list === undefined) return [...head, el('div', { class: 'mid' }, dots())];
  // Every account has the six at least: none is a list that didn't load.
  if (!list?.length) return [...head, el('div', { class: 'mid' }, el('p', { class: 'act', text: COPY.home.failed }), unloaded(pre.yoursWhy, () => { void loadYours(); render(); }))];
  return [...head, pre.yoursNote ? el('p', { class: 'err below', role: 'alert', text: pre.yoursNote }) : null,
    groups([COPY.yours.mine, list.filter((each) => each.mine).map(yourRow)], [COPY.yours.default, list.filter((each) => !each.mine).map(yourRow)])];
}

/* ------------------------------ signed out, and no account ------------------------------ */

const MARK = ['M5.621 2.5H13.357L6.164 21.5H5.621Q2.5 21.5 2.5 18.379V5.621Q2.5 2.5 5.621 2.5Z', 'M16.343 2.5H18.379Q21.5 2.5 21.5 5.621V18.379Q21.5 21.5 18.379 21.5H9.15Z'];
function mark(cls) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('class', cls);
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  for (const d of MARK) { const path = document.createElementNS(SVG, 'path'); path.setAttribute('d', d); svg.append(path); }
  return svg;
}

/** The extension's own sign-in, as the popup's Sign in does it. */
async function signIn(control) {
  if (pre.signingIn) return;
  control.disabled = true;
  pre.signingIn = true;
  if (toolsHome()) render();
  const answer = await chrome.runtime.sendMessage({ account: 'sign-in' }).catch(() => null);
  pre.signingIn = false;
  signInFailed = answer?.ok !== true;
  signInWhy = answer?.why ?? null;
  if (!signInFailed) take(answer);
  if (account?.signedIn === true) void loadPersonas();
  // History that couldn't be read for want of a sign-in is asked again too.
  if (account?.signedIn === true && pre.history === null) void loadHistory();
  // Only a sign-in that worked, to an account with Pro, says so ("Sign in again" runs while `account` still says signed in).
  if (!signInFailed && account?.signedIn === true && account.pro !== false) connect();
  render();
}

/**
 * Just signed in (here, or in the popup, which the sign-in window closes: the worker's `connected` in
 * chrome.storage.session): "You're connected" holds for a moment once drawn, then the panel goes on (first run or home).
 */
const CONNECTED_MS = 2000;
let connectedFor = null;
function connect() {
  pre.connected = true;
  if (pre.screen === 'signed-out') pre.screen = 'home';
  void Promise.resolve(chrome.storage.session.remove('connected')).catch(() => undefined);
}

const connected = () => [el('div', { class: 'mid connected', role: 'status' },
  el('span', { class: 'done-mark' }, icon('check')),
  el('h2', { class: 'hd', text: COPY.connected.line }),
  account?.email ? el('p', { class: 'task' }, `${COPY.connected.who} `, el('b', { 'data-email': true, text: account.email })) : null)];

/**
 * Signed out: the home of tools, "Before you ship" (locked 4 December 2026, build/extension-captures/styles/panel-mock.html),
 * and the screen each tool opens (`pre.out`). The look: Slop check (the detector, scanning at once), Squint test and
 * Notan test (the page seen through that look), Align check (the align and optical instruments). The feel: Heat map (the page's scores as colors) and Journeys, which
 * is Pro: its dark foot is the panel's own Sign in with Pro; signed in, it opens the personas (`openJourneys`).
 */
const OUT_TOOLS = { slop: 'design', squint: 'focus', notan: 'focus', align: 'check', heat: 'heat' };
/** A tool's screen that draws on the page while it is open, beside the detector's. */
const outLens = () => (['check', 'focus', 'heat'].includes(OUT_TOOLS[pre.out]) ? OUT_TOOLS[pre.out] : null);

function openTool(tool) {
  pre.out = tool;
  pre.menu = false;
  render();
  // Slop check scans the front tab at once, through the detector's own Scan this page (popup/popup.js), which knows the
  // pages it can't scan. The lenses check or draw as they open.
  if (tool === 'slop') document.getElementById('btn-scan')?.click();
  if (OUT_TOOLS[tool] === 'focus') void openFocus();
  if (tool === 'heat') void openHeat();
}
function leaveTool() {
  const was = pre.out;
  leaveLens();
  pre.out = 'home';
  render();
  app.querySelector(`[data-act="out-${was}"]`)?.focus();
}

/** Signed in, Journeys is a tool like the others: Back leads to the home of tools (the `signed-out` screen), and its tile here again. */
function leaveJourneys() {
  pre.out = 'home';
  pre.screen = 'signed-out';
  render();
  app.querySelector('[data-act="out-journeys"]')?.focus();
}
function openJourneys() {
  pre.menu = false;
  goHome();
  // The tab went to another site meanwhile: its personas.
  if (!stubbed && pre.personas !== undefined && siteOf(hereUrl) !== asked) void loadPersonas();
}

/** A tile: its name and line, and its picture (static markup from tiles.js, never page data). */
function tile(tool, cls) {
  const [name, line] = COPY.out[tool];
  const made = el('button', { class: `out-tile t-${tool} ${cls}`, type: 'button', 'data-act': `out-${tool}`, onclick: () => openTool(tool) },
    el('span', { class: 'out-nm' }, el('b', { text: name }), el('small', { text: line })));
  made.insertAdjacentHTML?.('beforeend', PICTURES[tool]);
  return made;
}
const group = (name) => el('div', { class: 'out-grp' }, el('h2', { text: name }), el('i'));

function signedOut() {
  if (pre.out !== 'home') return outScreen();
  const [name, line] = COPY.out.journeys;
  const signedIn = account?.signedIn === true;
  const noPro = signedIn && account.pro === false;
  const journeys = el('button', { class: 'out-tile t-journeys', type: 'button', 'data-act': noPro ? 'out-get-pro' : signedIn ? 'out-journeys' : 'sign-in', disabled: pre.signingIn, onclick: () => { if (noPro) getPro(); else if (signedIn) openJourneys(); else void signIn(journeys); } },
    el('span', { class: 'out-head' }, el('b', { text: name }), el('span', { class: 'out-chip', text: COPY.out.pro })), el('small', { text: line }));
  journeys.insertAdjacentHTML?.('beforeend', PICTURES.journeys);
  journeys.append(el('span', { class: 'out-cta' }, mark('mark'), el('span', { text: noPro ? COPY.notPro.getPro : signedIn ? COPY.out.start : COPY.signedOut.pro }), pre.signingIn ? dots() : el('span', { class: 'out-ar', text: '→' })));
  // Maya's walk shows where it is now once the tile is in the panel and its font is in (her bubble is measured in it).
  queueMicrotask(() => document.fonts?.ready.then(() => showJourneys(journeys)));
  playJourneys(() => app.querySelector('.t-journeys'));
  return [scanTop(),
    el('h1', { class: 'hd out-hd', text: COPY.out.headline }),
    group(COPY.out.look), el('div', { class: 'out-look' }, tile('slop', 'half'), tile('squint', 'half'), tile('notan', 'half'), tile('align', 'half')),
    group(COPY.out.feel), el('div', { class: 'out-feel' }, tile('heat', 'tall'), journeys),
    signInFailed && !pre.signingIn ? el('p', { class: 'err out-line', role: 'alert', text: signInWhy === 'copy' ? COPY.signedOut.copy : COPY.signedOut.failed }) : null,
    pre.signingIn ? el('p', { class: 'task out-line', role: 'status', text: COPY.signedOut.signingIn }) : null,
    noPro ? noProFoot() : null];
}

/** A tool's screen: Back and the page it is on, the tool's name in the home's headline voice, then what it found. */
function outScreen() {
  // The detector's list names its first group in the panel's words, not the shared list's "AI tells" (asked for before
  // scanBox takes the detector out of the page and into this screen).
  const list = document.getElementById('findings-list');
  if (list) list.dataset.labelSlop = COPY.out.slopGroup;
  // Squint test, Notan test and Heat map open on their question, which is their heading; their name shows only if they can't open.
  const looks = OUT_TOOLS[pre.out] === 'focus' && !unread();
  const asks = !unread() && (looks ? focus?.state !== 'failed' : pre.out === 'heat' && heat?.state !== 'failed');
  const box = pre.out === 'slop' || unread() ? scanBox() : pre.out === 'align' ? checkBox() : looks ? focusBox() : heatBox();
  return [top(hereUrl, { back: leaveTool, act: 'out-back', none: null }), asks ? null : el('h1', { class: 'hd out-hd', text: COPY.out[pre.out][0] }),
  el('div', { class: `out-body out-${looks ? 'focus' : pre.out}` }, box)];
}

/**
 * A signed-out check while it works: a line reading down a page, with the check's own words (`COPY.out.scanning`). Slop
 * check's is over the detector (hidden by panel.css), from the press of Scan until the detector has anything else to say;
 * Align check and Heat map draw nothing under it. Nothing shows for the first half second, so a quick check goes straight
 * to its results. How long one takes isn't known: the line only goes round. One element, moved by script and put back
 * after a redraw, so a redraw restarts neither the line nor the wait.
 * The rule core runs in the extension's offscreen document, which can share this page's thread and hold it for most of a
 * scan: only transform and opacity on layers of their own go on moving then, never a mask or anything stepped from here.
 */
const reading = { box: null, on: false, moves: [], back: null };
const EASE_OUT = 'cubic-bezier(.333, 1, .667, 1)';
function read() {
  const at = COPY.out.scanning[pre.out] ? app.querySelector('.out-body') : null;
  const scan = pre.out === 'slop' ? document.getElementById('panel-scan') : at?.firstElementChild ?? app;
  if (typeof scan?.animate !== 'function') return;
  const stop = () => { for (const move of reading.moves) move.cancel(); reading.moves = []; };
  const rest = () => { reading.box.classList.remove('on'); reading.box.querySelector('p').textContent = ''; };
  if (!at) {
    if (reading.box) { stop(); rest(); reading.box.remove(); }
    reading.on = false;
    return;
  }
  if (!reading.box) {
    reading.box = el('div', { class: 'reading' }, el('p', { role: 'status' }));
    reading.box.insertAdjacentHTML('afterbegin', READING);
  }
  const { box } = reading;
  if (box.parentElement !== at) at.append(box);
  const on = ['scanning', 'checking', 'drawing'].includes(scan.dataset.state) || 'asking' in scan.dataset;
  if (on === reading.on) return;
  reading.on = on;
  if (on) {
    stop();
    reading.back?.cancel();
    box.classList.add('on');
    box.querySelector('p').textContent = COPY.out.scanning[pre.out];
    reading.moves = [box.animate([{ opacity: 0 }, { opacity: 1 }], { duration: still() ? 1 : 350, delay: 500, easing: EASE_OUT, fill: 'both' })];
    if (still()) return;
    // Down in 2.6 s, and the ink runs on out of the page before the next pass, at 3.1 s. Each layer by its own height.
    const down = 2600 / 3100;
    const y = (percent) => `translateY(${percent}%)`;
    const round = { duration: 3100, delay: 500, iterations: Infinity, fill: 'backwards' };
    const move = (part, frames) => reading.moves.push(box.querySelector(part).animate(frames, round));
    move('.line', [{ transform: y(0), opacity: 0 }, { transform: y(6), opacity: 1, offset: .06 * down }, { transform: y(94), opacity: 1, offset: .94 * down }, { transform: y(100), opacity: 0, offset: down }, { transform: y(100), opacity: 0 }]);
    // The window from above the page to below it, and the page in it the other way: together they come to nothing.
    const top = [-90, 150, 242.3];
    move('.ink', top.map((at, i) => ({ transform: y(at / 90 * 100), offset: [0, down, 1][i] })));
    move('.ink svg', top.map((at, i) => ({ transform: y(-at / 240 * 100), offset: [0, down, 1][i] })));
    return;
  }
  const seen = Number(getComputedStyle(box).opacity);
  if (still() || seen === 0) { stop(); rest(); } else {
    // It leaves first, so its word and the count are never read through each other.
    const gone = box.animate([{ opacity: seen }, { opacity: 0 }], { duration: 90, fill: 'forwards' });
    gone.onfinish = () => { stop(); rest(); };
    reading.moves.push(gone);
  }
  // Not one of `moves`: the picture's end would cut it short.
  if (!still()) reading.back = scan.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 220, delay: seen ? 70 : 0, easing: EASE_OUT, fill: 'backwards' });
}
// The detector says what it is doing in its own attributes (popup/popup.js).
if (globalThis.MutationObserver && document.getElementById('panel-scan')) new MutationObserver(() => { reachable(); read(); }).observe(document.getElementById('panel-scan'), { attributes: true, attributeFilter: ['data-state', 'data-asking'] });

/** Signed out from the panel: the account as the worker then says it, else simply signed out. */
async function signOut() {
  const answer = await chrome.runtime.sendMessage({ account: 'sign-out' }).catch(() => null);
  account = answer?.ok === true && answer.available === true ? answer : { ...account, signedIn: false };
  // From any screen with the cog: the next person to sign in starts at the home.
  if (screen() === 'end') ended = true;
  // A plan, or one still being made (`plan` drops its answer once the screen has gone), goes with the account.
  if (['signed-out', 'make', 'history', 'personas', 'planning', 'plan'].includes(pre.screen)) pre.screen = 'home';
  pre.plan = null;
  pre.personas = undefined;
  pre.apps = undefined;
  pre.menu = false;
  pre.connected = false;
  render();
}

/**
 * After Get Pro, the account is asked again every few seconds for ten minutes, until it has Pro or this screen goes:
 * the checkout runs in a tab beside the panel, which need not lose or regain focus, and Pro lands a moment after paying.
 * Only a clear answer is taken (Pro, or signed out): one with no word on Pro (the server out of reach) changes nothing.
 */
const PRO_EVERY = 5000;
const settled = (answer) => answer?.pro === true || answer?.signedIn === false;
let proUntil = 0;
let proTimer = null;
const proAgain = () => { proTimer = setTimeout(() => { if (screen() === 'not-pro' && Date.now() < proUntil) void knowAccount(settled).finally(proAgain); else proTimer = null; }, PRO_EVERY); };
function awaitPro() {
  proUntil = Date.now() + 10 * 60 * 1000;
  if (!proTimer) proAgain();
}
/** Asked again on a look (the panel focused, another tab, the tab gone elsewhere): once in 2 s at most, and without Pro, a clear answer only. */
let lookedAt = -Infinity;
function relook() {
  if (Date.now() - lookedAt < 2000) return;
  lookedAt = Date.now();
  void knowAccount(screen() === 'not-pro' ? settled : undefined);
}

/** Get Pro: the checkout in a tab beside the panel, and the account asked again until Pro lands. */
function getPro() {
  awaitPro();
  void chrome.runtime.sendMessage({ account: 'get-pro' }).catch(() => undefined);
}
/** Signed in without Impeccable Pro, by the server's word: the home of tools, its Journeys tile Get Pro, and one line under it. */
const noProFoot = () => el('p', { class: 'no-pro' }, COPY.notPro.line, ' ',
  el('button', { type: 'button', 'data-act': 'another-account', onclick: () => { void signOut(); }, text: COPY.notPro.other }));
const notPro = () => signedOut();

/** No account here (a server not yet offering sign-in): the detector alone. */
const terminal = () => [scanTop(), scanBox()];

/* ------------------------------ first run ------------------------------ */

/** The first time the panel is signed in, before the home: two screens, then never again (chrome.storage.local `firstRunSeen`). */
const foot = (on, action, text, onclick) => el('div', { class: 'fr-foot' },
  el('div', { class: 'fr-dots', 'aria-hidden': true }, Array.from({ length: 2 }, (_, i) => el('i', { class: i === on ? 'on' : '' }))),
  button(action, text, 'gold full tall', onclick));

function beforeYouStart() {
  const words = COPY.firstRun.before;
  return [
    el('div', { class: 'fr-mid' }, el('h2', { class: 'hd', text: words.title }),
      el('ul', { class: 'fr-list' }, words.points.map(([name, fact, more, link]) => el('li', { class: name === 'warn' ? 'warn' : '' }, icon(name),
        el('span', {}, el('b', { text: fact }), ' ', more, link ? [' ', el('a', { href: link[1], target: '_blank', rel: 'noreferrer', text: link[0] })] : null))))),
    foot(0, 'got-it', words.next, () => { pre.screen = 'tab-group'; render(); }),
  ];
}

function tabGroup() {
  const words = COPY.firstRun.tabGroup;
  const person = picked() ?? { name: words.example };
  return [
    el('div', { class: 'fr-mid' },
      el('div', { class: 'fr-art', 'aria-hidden': true },
        el('div', { class: 'tg-strip' }, el('span', { class: 'tg-chip', text: COPY.tabGroup(person.name) }), el('span', { class: 'tg-tab in' }, icon('tab'), words.site), el('span', { class: 'tg-tab out' }, icon('tab'), words.other)),
        el('div', { class: 'tg-page' }, el('span', { class: 'tg-line' }), el('span', { class: 'tg-line s' }), el('span', { class: 'tg-pill' }, face(person, 18), `${COPY.badge.here(person.name)} · ${COPY.badge.step(2)}`))),
      el('h2', { class: 'hd', text: words.title }), el('p', { class: 'fr-p', text: words.line })),
    foot(1, 'start-walking', words.next, () => { pre.screen = 'home'; void chrome.storage.local.set({ firstRunSeen: true }).catch(() => undefined); render(); }),
  ];
}

/* ------------------------------ drawing ------------------------------ */

/** Which screen the panel shows now. */
function screen() {
  if (isLive(view)) return 'walking';
  const over = (view.state === 'done' && (here === undefined || view.tab === here)) || view.state === 'stopped' || view.state === 'failed';
  if (over && !ended) return 'end';
  if (account === undefined) return 'loading';
  if (!account) return 'terminal';
  if (account.signedIn !== true) return 'signed-out';
  if (account.pro === false) return 'not-pro';
  if (pre.connected) return 'connected';
  return pre.screen;
}

const SCREENS = { loading, walking: walkingScreen, end, terminal, 'signed-out': signedOut, 'not-pro': notPro, connected, home, make: maker, planning, plan: planned };

/**
 * The mark over an empty panel, while a screen has nothing to draw yet. It is beside the screens, not in one, so a
 * redraw, or the personas' wait after the account's, leaves it as it is. panel.css holds it back at first: a quick load
 * shows none. The screen that ends the wait fades in, after the mark's own fade if the mark was showing.
 */
let waiting = null;
function wait(on) {
  if (on === Boolean(waiting)) return;
  if (on) { waiting = el('div', { class: 'opening', 'aria-hidden': 'true' }, mark('mark')); document.body.append(waiting); return; }
  const gone = waiting;
  waiting = null;
  if (still() || typeof app.animate !== 'function') { gone.remove(); return; }
  const seen = Number(getComputedStyle(gone).opacity);
  gone.animate([{ opacity: seen }, { opacity: 0 }], { duration: 180, fill: 'forwards' }).onfinish = () => gone.remove();
  app.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 260, delay: 170 * seen, easing: 'cubic-bezier(.333, 1, .667, 1)', fill: 'backwards' });
}

function render() {
  const shown = screen();
  if (shown !== voiceAt) hush();
  // Away from a check (a walk starting, signing out), what it drew leaves the page with it.
  if (!(toolsHome(shown) && outLens())) leaveLens();
  // The account popover belongs to the screens that have the cog: another screen closes it.
  if (!['home', 'planning', 'signed-out', 'not-pro', 'terminal', 'make', 'history', 'personas', 'end'].includes(shown)) pre.menu = false;
  // The moment's time runs from when it is first drawn; a stand-in holds it.
  // Back to no Pro (a Scan walk over) within Get Pro's ten minutes: asked again, as before.
  if (shown === 'not-pro' && !proTimer && Date.now() < proUntil) proAgain();
  tickAsk();
  if (shown === 'connected' && !connectedFor && !stubbed) connectedFor = setTimeout(() => { pre.connected = false; connectedFor = null; render(); }, CONNECTED_MS);
  const focused = document.activeElement?.getAttribute?.('data-act');
  // The task box keeps its caret across a redraw, as anything else focused keeps its focus.
  const caret = focused === 'task' ? [document.activeElement.selectionStart, document.activeElement.selectionEnd] : null;
  const body = document.body;
  body.dataset.state = view.state;
  body.dataset.screen = shown;
  body.dataset.account = account ? (account.signedIn === true ? 'signed-in' : 'signed-out') : 'off';
  body.dataset.steps = String(view.steps.length);
  body.dataset.ask = view.ask?.kind ?? '';
  body.dataset.reason = view.state === 'failed' ? view.failure?.reason ?? '' : '';
  app.className = `screen screen-${shown}`;
  // Scan's box lives in the page, not in a screen: put it back in the body before the screens are swapped, or it goes with them.
  // Another tool draws in its place, so it goes back too.
  if (!SCANS.has(shown) || (toolsHome(shown) && pre.out !== 'slop')) { const box = document.getElementById('panel-scan'); if (box && box !== app) { box.hidden = true; if (box.parentElement !== document.body) document.body.append(box); } }
  // A step list the person scrolled away from its top (the current step) stays where they put it as new steps come.
  const list = app.querySelector('.sofar');
  const kept = list && list.scrollTop > 4 ? { top: list.scrollTop, height: list.scrollHeight } : null;
  const drawn = SCREENS[shown]().filter(Boolean);
  // On the walking screen the steps list is the one already shown, its rows kept, so they can move (`ease`).
  const steps = shown === 'walking' && list ? drawn.findIndex(isSteps) : -1;
  const was = steps >= 0 ? placed(list) : null;
  for (const move of stepMoves) move.cancel();
  stepMoves = [];
  if (steps >= 0) drawn[steps] = keepSteps(list, drawn[steps]);
  app.replaceChildren(...drawn);
  if (shown === 'home') trimAbout();
  wait(drawn.length === 0);
  // While Slop check is open the detector scans each page it comes to by itself (popup/popup.js `auto`).
  const detector = document.getElementById('panel-scan');
  const auto = onSlop();
  if (!auto && prefs.length && prefs[0].parentElement?.id !== 'scan-prefs') document.getElementById('scan-prefs')?.prepend(...prefs);
  if (detector?.dataset && (detector.dataset.auto === 'yes') !== auto) {
    if (auto) detector.dataset.auto = 'yes'; else delete detector.dataset.auto;
    detector.dispatchEvent?.(new Event('auto'));
  }
  read();
  const now = kept && app.querySelector('.sofar');
  if (now) now.scrollTop = kept.top + (now.scrollHeight - kept.height);
  if (steps >= 0) ease(drawn[steps], was);
  for (const box of [...app.querySelectorAll('textarea.text'), ...app.querySelectorAll('.groups')]) { fade(box); box.addEventListener('scroll', () => fade(box)); box.addEventListener('input', () => fade(box)); }
  if (focused) app.querySelector(`[data-act="${focused}"]`)?.focus();
  if (caret) app.querySelector('[data-act="task"]')?.setSelectionRange?.(...caret);
}
// The first run's two screens, beside the literal above so that it merges with changes to it.
Object.assign(SCREENS, { before: beforeYouStart, 'tab-group': tabGroup, history, personas: yours });

/** Which tab this panel's window shows: asked when the panel opens, each time another tab comes to the front, and as it loads. */
async function look() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true }).catch(() => []);
  here = tab?.id ?? null;
  hereUrl = tab?.url ?? '';
  pageLoading = tab?.status === 'loading';
}

/**
 * The worker's word on the account. One that decides nothing (no answer, or the server not heard in time: `undecided`)
 * keeps what the panel had, Scan alone at first, and is asked again, later each time, until one does: a cold server
 * after a reload still gets its Sign in with Pro.
 */
let againMs = 0;
let againTimer = null;
function take(answer) {
  if (answer?.ok === true && answer.undecided !== true) { account = answer.available === true ? answer : null; againMs = 0; return; }
  if (account === undefined) account = null;
  if (againTimer) return;
  againMs = Math.min(againMs * 2 || 2000, 30_000);
  againTimer = setTimeout(() => { againTimer = null; void knowAccount(); }, againMs);
}

/** `taken`: whether to take this answer; every answer, but for Get Pro's rechecks. */
/** The newer version's link the home last drew (null for none): a line held back while the person typed is drawn later. */
let drawnUpdate = null;
async function knowAccount(taken = () => true) {
  const answer = await chrome.runtime.sendMessage({ account: 'status' }).catch(() => null);
  if (!taken(answer)) return;
  // Pro come just now (Get Pro paid for) counts as just signed in: no personas were asked for without it.
  const was = account?.signedIn === true && account.pro !== false;
  const before = screen();
  take(answer);
  if (account?.signedIn === true && account.pro !== false && (!was || pre.personas === null)) void loadPersonas();
  // Drawn again only when the screen changes, or a newer version's line comes or goes while nobody is typing (Greptile on
  // #1961): a redraw would take the task box, or Make a persona's description, from under the person's typing.
  // Against the line as last drawn, not the answer before: one held back while the person typed is drawn on the next
  // answer that comes while they don't (Greptile on #1961).
  const typing = ['TEXTAREA', 'INPUT'].includes(document.activeElement?.tagName);
  if (screen() !== before || (!typing && screen() === 'home' && (account?.update?.link ?? null) !== drawnUpdate)) render();
}

/** The walk's results page, as the worker kept it: only on the walk's own server (handoff.js `resultLink`). */
async function knowWalk() {
  const { walker: kept, walkUrl: url, handoff } = await chrome.storage.session.get(['walker', 'walkUrl', 'handoff']).catch(() => ({}));
  walker = kept ?? null;
  walkUrl = typeof url === 'string' && handoff?.socket ? resultLink(url, handoff.socket) : null;
}

async function start() {
  // The stand-in states are a development build's alone: the store build draws no walk screen without a walk.
  const stub = BUILD.devHosts ? params.get('stub') : null;
  const { walkWidth } = await Promise.resolve(chrome.storage?.local?.get('walkWidth')).catch(() => null) ?? {};
  if (WIDTHS.includes(walkWidth)) pre.width = ownWidth = walkWidth;
  if (stub !== null) {
    const { STUBS, PRE, HISTORY, FEED } = await import('./stub.js');
    stubbed = true;
    // Listening, drawn still: the bars as the stand-in's levels, and Stop goes back to the box.
    if (PRE[stub]?.levels) { voice = { stop() { voice = null; pre.levels = null; render(); }, drop() {}, retype() {} }; voiceAt = PRE[stub].screen ?? 'home'; }
    view = STUBS[stub] ?? STUBS.idle;
    Object.assign(pre, { history: HISTORY }, PRE[stub] ?? PRE.home);
    account = { signedIn: stub !== 'signed-out' && stub !== 'signing-in', pro: stub !== 'not-pro', email: 'dana@example.com', ...(stub === 'home-update' ? { update: { version: '1.5.0.2', link: 'https://impeccable.reviews/app/-/settings/plan' } } : {}) };
    if (pre.personas?.length) choose(pre.pick);
    walker = picked();
    walkUrl = 'https://impeccable.reviews/app/tidy/outings/o-7f3a';
    // A stand-in with the defaults is on an address none of the person's apps is at (`here`).
    hereUrl = pre.here ?? 'https://tidy.example/';
    act = (action) => { view = reduce(view, { type: action }); render(); };
    // A stand-in that goes on: its next step every 1.5 s while the walk is live.
    const feed = [...(FEED[stub] ?? [])];
    const next = () => { if (feed.length === 0 || !isLive(view)) return; view = reduce(view, { type: 'step', step: feed.shift() }); render(); setTimeout(next, 1500); };
    if (feed.length > 0) setTimeout(next, 1500);
  } else {
    // An agent's run that opened this panel is over (agent.js `leavePanel`): it closes, as it was before. Only the
    // extension's own worker says so.
    chrome.runtime.onMessage?.addListener((message, sender) => {
      if (message?.action === 'views-moved' && sender.id === chrome.runtime.id) { if (heat && sender.tab?.id === heat.tab) void workHeat(); }
      // The pointer back on the page, or a press there, which lets go of what is selected (the page has already).
      if (message?.action === 'page-pointer-active' && sender.id === chrome.runtime.id && checked && message.tabId === checked.tab) { if (message.pressed) alignCards?.letGo(true); else if (!markPointed) alignCards?.leave(true); }
      if (message?.action === 'align-point' && sender.id === chrome.runtime.id && checked?.rows && sender.tab?.id === checked.tab) pointMark(message);
      if (message?.agentPanel !== 'close' || sender.id !== chrome.runtime.id || sender.tab) return;
      void chrome.windows?.getCurrent?.().then((mine) => { if (mine?.id === message.windowId) globalThis.close?.(); }).catch(() => undefined);
    });
    act = async (action) => {
      if (sitePrompt && (action === 'once' || action === 'always') && Date.now() < sitePromptReadyAt) return;
      pre.refused = null;
      const answer = await chrome.runtime.sendMessage({ control: action }).catch(() => null);
      // Continue or hand-back refused (the sign-in still shows): the pause as it stands, drawn again with why, focus kept.
      if (answer?.ok === true || (action !== 'resume' && action !== 'handback')) return;
      pre.refused = typeof answer?.why === 'string' ? answer.why : null;
      const { view: now } = await chrome.storage.session.get('view').catch(() => ({}));
      if (now?.v === 1) view = now;
      render();
      app.querySelector(`[data-act="${action}"]`)?.focus();
    };
    chrome.storage.session.onChanged.addListener((changes) => {
      if (changes.walker || changes.walkUrl) void knowWalk().then(render);
      // Signed in from the popup while the panel is open.
      if (changes.connected?.newValue === true) { connect(); void knowAccount().then(render); }
      if (!changes.view) return;
      const wasLive = isLive(view);
      view = changes.view.newValue ?? emptyView(false);
      // A standalone site-approval popup closes as soon as its question is answered or gone.
      if (sitePrompt && !view.ask) { globalThis.close?.(); return; }
      if (wasLive && !isLive(view)) void historyAfterWalk();
      // The end's count as its review settles it: `finish` may come before or after the tab is let go.
      void settleEnd();
      // A refusal is said only for the pause it was refused at: gone once the walk goes on or ends.
      if (view.state !== 'paused' && view.state !== 'takeover') pre.refused = null;
      if (isLive(view)) { ended = false; pre.settled = null; }
      render();
    });
    // Another address may be another app's: its personas, or the defaults.
    // Not under a plan or a walk: their persona stays the one they were started with.
    // Asked only while the home shows, once the tab has settled on another site for half a second: the origin alone.
    let settling = null;
    const moved = () => {
      clearTimeout(settling);
      settling = setTimeout(() => { if (siteOf(hereUrl) !== asked && screen() === 'home' && pre.personas !== undefined && account?.signedIn === true && account.pro !== false) void loadPersonas(); }, 500);
    };
    // Without Pro, back from another tab or the tab gone elsewhere (paid there, maybe): asked again.
    chrome.tabs.onActivated.addListener(() => { movedAt = 0; if (screen() === 'not-pro') relook(); void look().then(() => { moved(); turned(); render(); }); });
    // Scan, and the screens before Pro, name the tab's site: drawn again only when the site changes, as a redraw moves its box.
    // Only the #fragment moved (a page that marks its section in the address as it scrolls): the same page, nothing to draw.
    // Chrome sends it with a status, as it does a load: `loading` and the address, then `complete`.
    // A page that loaded again (a reload keeps its address) took what a check drew with it: the check runs again once it
    // has loaded, as does one that failed on a page just arrived. Off the screen, none is kept (`leaveLens`).
    chrome.tabs.onUpdated?.addListener((tabId, change) => {
      if (tabId !== here) return;
      const within = change.url && change.url !== hereUrl && pageOf(change.url) === pageOf(hereUrl);
      if (change.status === 'loading' && !within) pageLoading = true;
      if (change.status === 'complete' && pageLoading) {
        pageLoading = false;
        pageLoads += 1;
        if (checked && (checked.state !== 'checking' || checked.held)) void runCheck();
        if (heat && !heat.port) void openHeat();
        if (focus?.state === 'failed' || (focus?.state === 'on' && !focus.port)) void openFocus(); else lookOver();
      }
      if (within) hereUrl = change.url;
      if (within || !change.url) return;
      movedAt = Date.now();
      if (screen() === 'not-pro') relook();
      const site = hostOf(hereUrl) !== hostOf(change.url);
      hereUrl = change.url;
      moved();
      if ((screen() === 'home' || (SCANS.has(screen()) && (site || (toolsHome() && outLens() === 'check')))) && !isLive(view)) render();
    });
    const [{ view: kept }, { connected: just } = {}] = await Promise.all([chrome.storage.session.get('view'), Promise.resolve(chrome.storage.session.get('connected')).catch(() => ({})), look(), knowWalk()]);
    // Register this tab-scoped panel with the toolbar so clicking the icon again toggles it closed and closing disables it.
    // Skip for standalone site-approval popup windows so closing them never touches tab sidePanel options.
    if (!sitePrompt && Number.isInteger(here)) ownTab ??= here;
    if (!sitePrompt && ownTab !== null && typeof chrome.runtime?.connect === 'function') {
      let panelClosing = false;
      addEventListener('pagehide', () => { panelClosing = true; });
      const registerPanel = () => {
        if (panelClosing || !chrome.runtime?.id) return;
        const connectedAt = Date.now();
        try {
          const panelPort = chrome.runtime.connect({ name: 'panel-tab' });
          panelPort?.onMessage?.addListener((message) => {
            if (message?.close === true) {
              panelClosing = true;
              globalThis.close?.();
            }
          });
          panelPort?.onDisconnect?.addListener(() => {
            if (!panelClosing && chrome.runtime?.id && Date.now() - connectedAt > 250) setTimeout(registerPanel, 0);
          });
          panelPort?.postMessage({ tabId: ownTab });
        } catch { /* worker unavailable */ }
      };
      registerPanel();
    }
    if (kept?.v === 1) view = kept;
    if (sitePrompt && !view.ask) { globalThis.close?.(); return; }
    void settleEnd();
    if (just === true) connect();
    if (!(await chrome.storage.local.get('firstRunSeen').catch(() => ({}))).firstRunSeen) pre.screen = 'before';
    // Asked again whenever the panel is looked at: a sign-in in the popup shows here.
    if (BUILD.account) { void knowAccount(); addEventListener('focus', relook); }
    // Wakes a worker Chrome put to sleep, so a walk it lost is not shown as still going.
    act('hello');
  }
  render();
}

// The panel closing ends the mic: the recognition and the stream the bars read.
// The panel closing ends a check too: what it drew leaves the page.
addEventListener('pagehide', () => hush());
addEventListener('pagehide', () => leaveLens());

void start();
