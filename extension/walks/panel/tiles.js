/**
 * The signed-out home's pictures (locked 4 December 2026, build/extension-captures/styles/panel-mock.html): pure ink on
 * white, gold only on the one thing that matters. Each is static SVG markup, made here and never from page data, so the
 * panel sets it as HTML. Their motion is in panel.css ("signed-out home"): the look's tiles play on hover, Journeys
 * plays by itself (`playJourneys`).
 */

import { COPY } from './copy.js';

const I = '#171614';
const svg = (cls, viewBox, body, extra = '') => `<svg class="${cls}" viewBox="${viewBox}" aria-hidden="true" fill="none" stroke="${I}" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"${extra}>${body}</svg>`;

/* Slop check, "live dot": a page with a pill above its headline holding one gold dot; on hover a lens moves onto the
   pill and shows it bigger, and the dot pings twice. */
const PILL = '<rect x="42" y="29.5" width="40" height="10" rx="5" fill="#fff"/><circle class="ping" cx="48.5" cy="34.5" r="2.6" stroke-width=".8"/><circle class="gold" cx="48.5" cy="34.5" r="2.6" stroke-width="1"/><path d="M55 34.5h21" stroke-width="1.4"/>';
const SLOP = `<rect x="28" y="22" width="118" height="76" rx="8" fill="#fff"/>${PILL}
  <rect x="42" y="45" width="62" height="9" rx="2" fill="${I}" stroke="none"/><path d="M42 62h82M42 70.5h66"/><rect x="42" y="79" width="36" height="11" rx="5.5"/>
  <g class="lens"><clipPath id="out-lc"><circle cx="150" cy="78" r="18.2"/></clipPath>
  <path class="halo" d="M163.5 91.5 176 104" stroke="#fff" stroke-width="8.5"/><circle class="glass" cx="150" cy="78" r="19" fill="#fff"/>
  <g class="mag" clip-path="url(#out-lc)"><g transform="translate(150 78) scale(1.7) translate(-50 -34.5)" style="transform-box:view-box;transform-origin:0 0">${PILL}</g></g>
  <circle cx="150" cy="78" r="19"/><path d="M163.5 91.5 176 104" stroke-width="4.2"/></g>`;

/* Squint test's and Notan test's tiles on the home: its page gone soft but for the gold button, the corners on it while
   hovered; and a page in black and white, its button as easy to find on either. */
const SQUINT = `<defs><filter id="out-soft" x="-.3" y="-.6" width="1.6" height="2.2"><feGaussianBlur stdDeviation="2"/></filter></defs><rect x="22" y="6" width="126" height="86" rx="7" fill="#fff"/>
  <g filter="url(#out-soft)"><rect x="34" y="17" width="56" height="9" rx="2" fill="${I}" stroke="none"/><path d="M34 34h70M34 42h54"/><rect x="98" y="52" width="38" height="28" rx="3"/></g>
  <rect class="gold" x="34" y="56" width="32" height="11" rx="5.5"/><g stroke-width="2.2"><path class="c1" d="M28 20v-8h8"/><path class="c2" d="M142 20v-8h-8"/><path class="c3" d="M28 78v8h8"/><path class="c4" d="M142 78v8h-8"/></g>`;
const NOTAN = `<rect x="22" y="6" width="126" height="86" rx="7" fill="#fff"/><path d="M22 48h126v37a7 7 0 0 1-7 7H29a7 7 0 0 1-7-7z" fill="${I}"/>
  <rect x="34" y="17" width="56" height="9" rx="2" fill="${I}" stroke="none"/><rect x="102" y="17" width="34" height="22" rx="3" fill="${I}" stroke="none"/><rect x="34" y="34" width="40" height="5" rx="2" fill="${I}" stroke="none"/>
  <rect class="gold" x="34" y="62" width="44" height="15" rx="7.5"/><rect x="96" y="60" width="40" height="20" rx="3" fill="#fff"/>`;

const ALIGN = `<path d="M40 4v92" stroke-dasharray="3 3"/>
  <rect x="40" y="12" width="98" height="32" rx="4" fill="#fff"/><rect x="50" y="21" width="40" height="7" rx="1.5" fill="${I}" stroke="none"/><path d="M50 35h58"/>
  <rect class="acc gap" x="40" y="54" width="8" height="34" stroke="none"/>
  <g class="off"><rect x="48" y="54" width="90" height="34" rx="4" fill="#fff"/><path d="M58 65h50M58 74h36"/></g>`;

/* Heat map, halftone with two spots (top left, lower right): dots grow with attention, only the upper spot reaches gold;
   on hover they swell outward from it. */
const SPOTS = [[66, 50, 1, 20], [90, 140, .75, 17]];
const heatOf = (x, y) => Math.min(1, SPOTS.reduce((s, [hx, hy, w, r]) => s + w * Math.exp(-((x - hx) ** 2 + (y - hy) ** 2) / (2 * r * r)), 0));
const DOTS = [...Array(17)].flatMap((_, row) => [...Array(9)].map((_, col) => {
  const x = 32 + col * 11, y = 16 + row * 11.6, h = heatOf(x, y);
  if (h < .25) return '';
  const paint = h > .8 ? 'class="ht gold" stroke-width=".8"' : `class="ht" fill="${I}" stroke="none"`;
  return `<circle ${paint} style="--d:${Math.hypot(x - SPOTS[0][0], y - SPOTS[0][1]) | 0}" cx="${x}" cy="${+y.toFixed(1)}" r="${(.5 + 3.5 * h).toFixed(2)}"/>`;
})).join('');
const HEAT = `<rect x="22" y="6" width="106" height="200" rx="9" fill="#fff"/><clipPath id="out-hc"><rect x="22" y="6" width="106" height="200" rx="9"/></clipPath>
  <g clip-path="url(#out-hc)">${DOTS}</g><rect x="22" y="6" width="106" height="200" rx="9"/>`;

/* Journeys (locked 18 December 2026, build/journeys-tile): Maya walks a site. Big outline windows (Home, Pricing, Sign up,
   Checkout) slide past one by one; her cursor glides to each, and its bubble says only the problem she hits there. Under
   the pages, her photo and one running line: where she is, then how many issues she has found. At Checkout she clicks
   Buy, the picture's only gold, and smiles; the line keeps her count. `playJourneys` runs it. */
const ARROW = 'M0 0L12.4 4.8L6.9 6.9L4.8 12.4Z';
/* Each page drawn in a 104 by 60 box, outlines only; `at` is where her cursor goes in that box. */
const JPAGES = [
  { at: [93, 3], body: `<path d="M70 3h10M86 3h16"/><path d="M0 16h50M0 25h60M0 32h42"/><rect x="0" y="42" width="26" height="10" rx="5"/>
    <rect x="68" y="13" width="36" height="34" rx="3"/><path d="M68 42l11-10 8 7 6-5 11 8"/><circle cx="96" cy="21" r="2.5"/>` },
  { at: [52, 49], body: [0, 36, 72].map((x) => `<rect x="${x}" y="2" width="32" height="56" rx="3"/>
    <path d="M${x + 7} 11h18M${x + 7} 22h12M${x + 7} 30h16M${x + 7} 36h10"/><rect x="${x + 7}" y="45" width="18" height="8" rx="4"/>`).join('') },
  { at: [60, 19], body: '<path d="M0 4h36"/><rect x="0" y="13" width="82" height="11" rx="3"/><rect x="0" y="29" width="82" height="11" rx="3"/><rect x="0" y="46" width="40" height="12" rx="6"/>' },
  { at: [68, 46], body: `<path d="M0 4h54M0 12h36M84 4h20M0 22h104"/>
    <rect class="jbuy" x="30" y="32" width="44" height="18" rx="9" fill="#fff"/><text x="52" y="44.6" font-size="10" font-weight="600" text-anchor="middle" fill="${I}" stroke="none">${COPY.out.walk.buy}</text>` },
];
const JW = 184, JH = 166, JGAP = 196, JX = 28, JY = 4, JVW = 240, JVH = 190;
const jwin = (p) => {
  const x = JX + p * JGAP, cx = x + 10, cy = JY + 30, cw = JW - 20, ch = JH - 38, s = Math.min(cw / 104, ch / 60);
  const ox = cx + (cw - 104 * s) / 2, oy = cy + (ch - 60 * s) / 2, page = JPAGES[p];
  return {
    at: [+(ox + page.at[0] * s - p * JGAP).toFixed(1), +(oy + page.at[1] * s).toFixed(1)],
    svg: `<g class="jwin"><rect x="${x}" y="${JY}" width="${JW}" height="${JH}" rx="9" fill="#fff"/><path d="M${x} ${JY + 21}h${JW}"/>
      ${[10, 17, 24].map((d) => `<circle cx="${x + d}" cy="${JY + 10.5}" r="1.8" fill="${I}" stroke="none"/>`).join('')}
      <text x="${x + 34}" y="${JY + 15}" font-size="11.5" font-weight="600" fill="${I}" stroke="none">${COPY.out.walk.pages[p]}</text>
      <g transform="translate(${ox.toFixed(2)} ${oy.toFixed(2)}) scale(${s.toFixed(4)})" stroke-width="${(1.25 / s).toFixed(3)}">${page.body}</g></g>`,
  };
};
const JWINS = JPAGES.map((_, p) => jwin(p));
const JOURNEYS = `<svg class="pic jp" viewBox="0 0 ${JVW} ${JVH}" aria-hidden="true" fill="none" stroke="${I}" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round">
  <g class="jstrip">${JWINS.map((w) => w.svg).join('')}</g><circle class="jring" cx="0" cy="0" r="10"/>
  <g class="jcur"><path class="arw" d="${ARROW}" transform="scale(1.45)" fill="${I}" stroke="#fff" stroke-width="1.6" paint-order="stroke"/>
    <g class="jbpos"><g class="jbub"><rect class="jbb" x="0" y="0" height="24" rx="7" fill="${I}" stroke="none"/>
    <text class="jsay" x="9" y="16.4" font-size="13.5" font-weight="600" fill="#fff" stroke="none"></text></g></g></g></svg>
  <span class="jrow" aria-hidden="true"><span class="jface" data-mood="calm">${['calm', 'puzzled', 'happy'].map((m) => `<img class="${m}" src="maya/${m}.webp" alt="">`).join('')}</span><span class="jname">${COPY.out.walk.name}</span><span class="jline"><span></span></span></span>`;

/* Slop check while it scans: a long page in pale line; what the gold line has just passed is in ink, then pale again.
   The ink is a second page seen through a window that fades at its top (panel.css). `read` in panel.js moves them. */
const LONG = `<rect x="1" y="1" width="178" height="238" rx="9"/><path d="M1 22h178"/><path d="M14 12h22M122 12h12M142 12h24"/>
  <rect x="14" y="36" width="92" height="11" rx="2" fill="currentColor" stroke="none"/><path d="M14 58h106M14 67h80"/><rect x="14" y="78" width="42" height="13" rx="6.5"/>
  <rect x="14" y="106" width="152" height="54" rx="4"/><circle cx="146" cy="119" r="4.5"/><path d="M14 152l34-28 22 18 16-11 46 29"/>
  <path d="M14 176h44M14 186h34M14 196h40M68 176h44M68 186h36M68 196h26M122 176h44M122 186h30M122 196h38"/><path d="M1 214h178M14 227h30M136 227h30"/>`;
const long = (color) => `<svg viewBox="0 0 180 240" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" style="color:${color}">${LONG}</svg>`;
export const READING = `<div class="page">${long('var(--gray-2)')}<div class="ink">${long(I)}</div><div class="line"></div></div>`;

export const PICTURES = {
  slop: svg('pic', '22 14 160 96', SLOP),
  squint: svg('pic', '0 0 170 100', SQUINT),
  notan: svg('pic', '0 0 170 100', NOTAN),
  align: svg('pic', '0 0 170 100', ALIGN),
  heat: svg('pic', '0 0 150 230', HEAT),
  journeys: JOURNEYS,
};

/**
 * Journeys plays by itself, hover or not, one loop for the panel's life. The loop keeps where Maya is (`walk`) and each
 * step draws it on whichever Journeys tile is in the panel then (`find`), as the panel draws its screens again and again;
 * a tile drawn mid-run takes the moment at once (`showJourneys`), with nothing sliding in.
 */
const walk = { page: 0, at: [JWINS[0].at[0] - 30, JVH - 8], say: -1, mood: 'calm', line: '', buy: false, hide: false, cursor: false };
const W = COPY.out.walk;
/** Her line: where she is, or once she hits a problem on that page, how many she has found so far. */
const lineFor = (page, found) => (found > page ? W.found(found) : W.on(W.pages[page]));

function draw(tile, still) {
  const pic = tile?.querySelector?.('.jp');
  if (!pic?.querySelector) return;
  const $ = (sel) => pic.querySelector(sel);
  if (still) tile.classList.add('still');
  pic.classList.toggle('hide', walk.hide);
  $('.jstrip').style.transform = `translateX(${-JGAP * walk.page}px)`;
  pic.querySelectorAll('.jwin').forEach((w, i) => w.classList.toggle('now', i === walk.page));
  const cur = $('.jcur');
  cur.style.transform = `translate(${walk.at[0]}px, ${walk.at[1]}px)`;
  cur.style.opacity = walk.cursor ? 1 : 0;
  // Her bubble: laid out while hidden, under the cursor, slid left as far as it must to stay in the picture.
  const say = $('.jsay'), bub = $('.jbub');
  if (walk.say >= 0 && say.textContent !== W.says[walk.say] && say.getComputedTextLength) {
    say.textContent = W.says[walk.say];
    const w = say.getComputedTextLength() + 18, x = walk.at[0];
    const bx = Math.max(4 - x, Math.min(-10, JVW - 4 - x - w));
    $('.jbb').setAttribute('width', w);
    $('.jbpos').setAttribute('transform', `translate(${bx.toFixed(1)} 21)`);
    bub.style.transformOrigin = `${-bx}px 0`;
  }
  bub.classList.toggle('show', walk.say >= 0);
  $('.jbuy').classList.toggle('on', walk.buy);
  const row = tile.querySelector('.jrow');
  row.querySelector('.jface').dataset.mood = walk.mood;
  roll(row.querySelector('.jline'), walk.line, still);
  if (still) { void tile.offsetWidth; setTimeout(() => tile.classList.remove('still'), 30); }
}
/* The running line rolls: the old words slide up and out, the new ones come up from below. */
function roll(box, text, still) {
  const old = box.lastElementChild;
  if (old?.textContent === text) return;
  if (still || !old?.textContent) { box.replaceChildren(Object.assign(document.createElement('span'), { textContent: text })); return; }
  old.classList.add('up');
  setTimeout(() => {
    const next = Object.assign(document.createElement('span'), { textContent: text, className: 'down' });
    box.replaceChildren(next);
    void next.offsetWidth; // laid out below first, so it slides up into place
    next.classList.remove('down');
  }, 180);
}

/** Draws the moment on a tile just put in the panel, once its font is in (her bubble is measured in it). */
export function showJourneys(tile) { draw(tile, true); }

let playing = false;
/** The end of her walk, the whole story in one picture: what reduced motion shows. */
const END = () => ({ page: 3, at: JWINS[3].at, cursor: true, say: -1, hide: false, buy: true, mood: 'happy', line: W.found(3) });
export function playJourneys(find) {
  // Only where it can be seen: a page without matchMedia (the tests' stand-in DOM) never starts it.
  if (playing || typeof matchMedia !== 'function') return;
  playing = true;
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  // Reduced motion turned on mid-walk stops it at the next beat, on the still end; turned off, the walk starts again.
  const STILL = Symbol('still');
  const step = (change) => { Object.assign(walk, change); draw(find()); };
  const wait = (ms) => new Promise((done) => setTimeout(done, ms)).then(() => { if (reduced.matches) throw STILL; });
  // One walk at a time: `walking` while one runs, `queued` while one waits to start.
  let walking = false;
  let queued = null;
  const start = () => { if (walking || queued) return; queued = setTimeout(() => { queued = null; run(); }, 600); };
  const run = async () => {
    walking = true;
    try {
      if (reduced.matches) throw STILL;
      step({ hide: true }); await wait(450);
      Object.assign(walk, { page: 0, at: [JWINS[0].at[0] - 30, JVH - 8], say: -1, mood: 'calm', buy: false, line: lineFor(0, 0) });
      draw(find(), true);
      await wait(60);
      step({ hide: false, cursor: true }); await wait(500);
      for (let i = 0; i < 4; i++) {
        // The page slides in while she glides to it; a problem, her face, and the count go up together.
        step({ page: i, at: JWINS[i].at, line: lineFor(i, i) }); await wait(1050);
        if (i === 3) break;
        step({ say: i, mood: 'puzzled', line: lineFor(i, i + 1) }); await wait(1900);
        step({ say: -1, mood: 'calm' }); await wait(350);
      }
      const tile = find(), arw = tile?.querySelector('.jcur .arw'), ring = tile?.querySelector('.jring');
      arw?.classList.remove('press'); void arw?.getBBox?.(); arw?.classList.add('press');
      await wait(150);
      if (ring) { ring.setAttribute('cx', walk.at[0]); ring.setAttribute('cy', walk.at[1]); ring.classList.remove('go'); void ring.getBBox?.(); ring.classList.add('go'); }
      step({ buy: true, mood: 'happy', line: W.found(3) }); await wait(3200);
    } catch (stop) {
      if (stop !== STILL) throw stop;
      walking = false;
      Object.assign(walk, END());
      draw(find(), true);
      return;
    }
    run();
  };
  reduced.addEventListener?.('change', () => { if (!reduced.matches) start(); });
  if (reduced.matches) { Object.assign(walk, END()); return; }
  walk.line = lineFor(0, 0);
  start();
}

/** The box under a look before a pick: a pointer about to press what is framed. */
export const POINT = '<svg viewBox="0 0 34 34" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 8V2h6M22 2h6v6M2 18v6h6"/><path class="cur" d="M15 12l15 6-6.500 2.500L21 27z" fill="var(--gold)"/></svg>';

/* Why each look matters: two small pages that differ in one thing, the first one's easy to see and the second one's not.
   What a page holds goes through the look (`fc-blur`, `fc-gray` in panel.css); its edge stays sharp. */
const bar = (x, y, w, h, fill = I, r = h / 2) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" fill="${fill}" stroke="none"/>`;
const word = (x, y, size, text) => `<text x="${x}" y="${y}" font-size="${size}" font-weight="800" fill="${I}" stroke="none" font-family="Albert Sans" letter-spacing="-.02em">${text}</text>`;
const pair = (look, ...pages) => `<svg viewBox="0 0 164 72" aria-hidden="true" fill="none" stroke="${I}" stroke-width="1.6" stroke-linejoin="round">${pages.map((inside, i) => `<clipPath id="fc-${look}-${i}"><rect x="1" y="1" width="76" height="70" rx="6"/></clipPath>
  <g transform="translate(${i * 86})">${bar(1, 1, 76, 70, '#fff', 6)}<g clip-path="url(#fc-${look}-${i})"><g class="fc-${look}">${inside}</g></g><rect x="1" y="1" width="76" height="70" rx="6"/></g>`).join('')}</svg>`;
const REST_OF = [[50, 58], [56, 50], [62, 55]].map(([y, w]) => bar(9, y, w, 2.2, '#77736b')).join('');
const HEADS = bar(18, 15, 42, 4) + bar(24, 23, 30, 4);
// The coral and the second green are the same gray (luma 148): without color, only the button's dashed edge is left.
export const PAIRS = {
  squint: pair('blur', word(8, 24, 20, 'Fresh') + word(8, 42, 20, 'bread') + REST_OF, word(8, 24, 7, 'Fresh bread') + REST_OF),
  notan: pair('gray', bar(0, 0, 78, 72, '#E6F0DF', 0) + HEADS + bar(17, 38, 44, 17, '#1F5B3C'),
    `${bar(0, 0, 78, 72, '#5FA77A', 0)}${HEADS}${bar(17, 38, 44, 17, '#F07F5A')}<rect x="17" y="38" width="44" height="17" rx="8.5" stroke-width="1.2" stroke-dasharray="2.5 3" opacity=".55"/>`),
};

/* Align check's cards, Now and Better: a small page (76 by 70) with one thing a little off, then in place. */
const dash = (d) => `<path d="${d}" stroke-width="1.2" stroke-dasharray="3 3"/>`;
const bag = (x, y) => `<g transform="translate(${x} ${y})"><path d="M-7-4H7L8 8H-8z" fill="var(--gold)"/><path d="M-3.5-4v-1.5a3.5 3.5 0 0 1 7 0V-4"/></g>`;
const ALIGNED = {
  side: (off) => `${dash('M13 4v62')}${bar(13, 12, 40, 6, I, 1.5)}${bar(13, 23, 50, 2.4, '#77736b')}${bar(13, 29, 42, 2.4, '#77736b')}${off ? bar(13, 40, 7, 18, 'var(--gold)', 0) : ''}<rect x="${off ? 20 : 13}" y="40" width="42" height="18" rx="3" fill="#fff"/>${bar(off ? 27 : 20, 47.8, 24, 2.6)}`,
  up: (off) => `${dash('M3 35h70')}${bar(8, 32, 14, 6, I, 1.5)}<rect x="30" y="${off ? 37 : 32}" width="14" height="6" rx="1.5" fill="var(--gold)" stroke-width="1"/>${bar(52, 32, 14, 6, I, 1.5)}`,
  icon: (off) => `<rect x="6" y="18" width="64" height="34" rx="9" fill="#fff"/>${bag(21, off ? 39.5 : 34)}<text x="34" y="40" font-size="15" font-weight="700" fill="${I}" stroke="none" font-family="Albert Sans" letter-spacing="-.02em">Cart</text>${dash('M0 35h9M65 35h11')}`,
  corner: (off) => `<rect x="11" y="10" width="120" height="100" rx="26" fill="var(--gold)"/><rect x="21" y="20" width="120" height="100" rx="${off ? 30 : 16}" fill="#fff"/>${bar(37, 38, 30, 3)}${bar(37, 46, 40, 3, '#77736b')}${bar(37, 54, 34, 3, '#77736b')}`,
};
export const ALIGN_BOX = '-21 -9 120 90';
export const ALIGN_PAIRS = Object.fromEntries(Object.entries(ALIGNED).map(([card, inside]) => [card, [true, false].map((off) => `<clipPath id="${off}"><rect x="1" y="1" width="76" height="70" rx="6"/></clipPath>
  ${bar(1, 1, 76, 70, '#fff', 6)}<g clip-path="url(#${off})"><g transform="translate(1 1)">${inside(off)}</g></g><rect x="1" y="1" width="76" height="70" rx="6"/>`)]));

/* Heat map: one thing that differs from what is around it, and the same one lost among others that all do. */
const cells = (fill) => [0, 1, 2].flatMap((row) => [0, 1, 2].map((col) => bar(9 + col * 21, 9 + row * 19.5, 18, 15, fill(row * 3 + col), 3))).join('');
const MANY = ['#f0432f', '#eebe2c', '#147a98', '#3f7358', '#f0432f', '#8a5bb5', '#eebe2c', '#147a98', '#ec6022'];
export const HEAT_PAIR = `<svg viewBox="0 0 164 72" aria-hidden="true" fill="none" stroke="${I}" stroke-width="1.6" stroke-linejoin="round">${[(i) => (i === 4 ? '#f0432f' : '#cfcdc8'), (i) => MANY[i]]
  .map((fill, i) => `<g transform="translate(${i * 86})"><rect x="1" y="1" width="76" height="70" rx="6" fill="#fff"/>${cells(fill)}</g>`).join('')}</svg>`;
/** Couldn't be made: a page with its colors not in. */
export const HEAT_NONE = `<svg viewBox="0 0 170 100" aria-hidden="true" fill="none" stroke="${I}" stroke-width="1.6"><rect x="22" y="6" width="126" height="86" rx="7" fill="#fff"/>${Array.from({ length: 9 * 14 }, (_, i) => {
  const x = 31 + i % 14 * 8.4;
  const y = 14 + Math.floor(i / 14) * 8.8;
  const heat = Math.min(1, Math.exp(-((x - 56) ** 2 + (y - 62) ** 2) / 420) + 0.62 * Math.exp(-((x - 118) ** 2 + (y - 30) ** 2) / 300));
  return heat > 0.16 ? `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${(0.6 + 3.1 * heat).toFixed(2)}" ${heat > 0.74 ? 'fill="#fff" stroke-width=".8"' : `fill="${I}" stroke="none"`}/>` : '';
}).join('')}</svg>`;
/** A small arrow after a link that opens a tab. */
export const OUT = '<svg viewBox="0 0 9 9" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M1 8 8 1M2.5 1H8v5.5"/></svg>';

/** Your journeys with none yet: a page, and a cursor at the end of its way across it. */
export const NO_JOURNEYS = '<svg viewBox="0 0 190 104" aria-hidden="true"><rect x="3" y="3" width="184" height="98" rx="10" fill="#fff"/><path d="M3 21h184"/><path d="M12 12h.1M20 12h.1M28 12h.1" stroke-width="3"/><path d="M26 78c20 0 18-34 42-34s20 30 44 30 20-28 34-30" stroke-dasharray="1 6"/><circle cx="26" cy="78" r="5" fill="#fff"/><path class="cur" d="M144 36l20 9-9 3-3 9z"/></svg>';
