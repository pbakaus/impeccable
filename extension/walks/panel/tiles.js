/**
 * The signed-out home's pictures (locked 4 December 2026, build/extension-captures/styles/panel-mock.html): pure ink on
 * white, gold only on the one thing that matters. Each is static SVG markup, made here and never from page data, so the
 * panel sets it as HTML. Their motion is in panel.css ("signed-out home"): the look's tiles play on hover, Journeys
 * plays by itself (`playJourneys`).
 */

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

/* Focus check's own two tiles: its page gone soft but for the gold button, the corners on it while that look is on or
   hovered; and a page in black and white, its button as easy to find on either. */
const SQUINT = `<defs><filter id="out-soft" x="-.3" y="-.6" width="1.6" height="2.2"><feGaussianBlur stdDeviation="2"/></filter></defs><rect x="22" y="6" width="126" height="86" rx="7" fill="#fff"/>
  <g filter="url(#out-soft)"><rect x="34" y="17" width="56" height="9" rx="2" fill="${I}" stroke="none"/><path d="M34 34h70M34 42h54"/><rect x="98" y="52" width="38" height="28" rx="3"/></g>
  <rect class="gold" x="34" y="56" width="32" height="11" rx="5.5"/><g stroke-width="2.2"><path class="c1" d="M28 20v-8h8"/><path class="c2" d="M142 20v-8h-8"/><path class="c3" d="M28 78v8h8"/><path class="c4" d="M142 78v8h-8"/></g>`;
const NOTAN = `<rect x="22" y="6" width="126" height="86" rx="7" fill="#fff"/><path d="M22 48h126v37a7 7 0 0 1-7 7H29a7 7 0 0 1-7-7z" fill="${I}"/>
  <rect x="34" y="17" width="56" height="9" rx="2" fill="${I}" stroke="none"/><rect x="102" y="17" width="34" height="22" rx="3" fill="${I}" stroke="none"/><rect x="34" y="34" width="40" height="5" rx="2" fill="${I}" stroke="none"/>
  <rect class="gold" x="34" y="62" width="44" height="15" rx="7.5"/><rect x="96" y="60" width="40" height="20" rx="3" fill="#fff"/>`;

/* Focus check, "camera focus": a page with a gold button; on hover the viewfinder corners snap onto the button. */
const FOCUS = `<rect x="22" y="6" width="126" height="86" rx="7" fill="#fff"/><rect x="34" y="17" width="56" height="9" rx="2" fill="${I}" stroke="none"/>
  <path d="M34 34h70M34 42h54"/><rect x="98" y="52" width="38" height="28" rx="3" fill="#fff"/><path d="M98 76l11-10 8 7 7-6 13 10"/>
  <rect class="gold" x="34" y="56" width="32" height="11" rx="5.5"/>
  <g stroke-width="2.2"><path class="b1" d="M28 20v-8h8"/><path class="b2" d="M142 20v-8h-8"/><path class="b3" d="M28 78v8h8"/><path class="b4" d="M142 78v8h-8"/></g>`;

/* Align check, "gap closes": a block a few pixels off the guide, the gap gold; on hover it slides into line. */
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

/* Journeys: a page like Focus check's with three persona cursors drawn like FigJam's (a dart and a plain name tag). Each
   run they move; Milo clicks the gold button and his tag turns into his question. All ink, the button the only gold. */
const ARROW = 'M0 0L12.4 4.8L6.9 6.9L4.8 12.4Z';
const cursor = ({ n, x, y, dx, dy, name, say }) => `<g transform="translate(${x} ${y})" style="transform-box:view-box;transform-origin:0 0"><g class="mv m${n}" style="--dx:${dx}px;--dy:${dy}px">
  <path class="arw" d="${ARROW}" fill="${I}" stroke="#fff" stroke-width="2.2" paint-order="stroke"/>
  <g transform="translate(9 13)" style="transform-box:view-box;transform-origin:0 0">
    <rect class="tg${say ? ' sp' : ''}" x="0" y="0" fill="${I}" stroke="none"/>
    <text class="nm" x="5" y="10.3" font-size="10" font-weight="600" fill="#fff" stroke="none">${name}</text>
    ${say ? `<text class="say" x="10" y="16.7" font-size="11.5" font-weight="600" fill="#fff" stroke="none">${say}</text>` : ''}
  </g></g></g>`;
const JOURNEYS = `<rect class="w" x="18" y="14" width="234" height="180" rx="10"/>
  <rect x="38" y="36" width="104" height="15" rx="2" fill="${I}" stroke="none"/><path d="M38 66h128M38 78h96"/>
  <rect class="gold jbtn" x="38" y="100" width="58" height="20" rx="10"/>
  <rect class="w" x="150" y="98" width="82" height="64" rx="5"/><circle cx="214" cy="113" r="5"/><path d="M150 155l22-20 15 13 12-9 33 22"/>
  <path d="M38 146h70M38 157h50"/>
  ${[{ n: 3, x: 22, y: 128, dx: 78, dy: -84, name: 'Robert' }, { n: 2, x: 128, y: 174, dx: -68, dy: -16, name: 'Maya' },
    { n: 1, x: 176, y: 62, dx: -84, dy: 50, name: 'Milo', say: 'Where does this go?' }].map(cursor).join('')}`;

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
  focus: svg('pic', '0 0 170 100', FOCUS),
  squint: svg('pic', '0 0 170 100', SQUINT),
  notan: svg('pic', '0 0 170 100', NOTAN),
  align: svg('pic', '0 0 170 100', ALIGN),
  heat: svg('pic', '0 0 150 230', HEAT),
  journeys: svg('pic', '0 0 270 250', JOURNEYS, ' preserveAspectRatio="xMidYMid meet"'),
};

/** Sizes each cursor tag to its name, and Milo's to his line: only once the picture is in the page and the font is in. */
export function sizeTags(root) {
  for (const tag of root.querySelectorAll('.tg')) {
    const g = tag.parentNode, say = g.querySelector('.say');
    tag.style.setProperty('--w0', `${g.querySelector('.nm').getComputedTextLength() + 10}px`);
    if (say) tag.style.setProperty('--w1', `${say.getComputedTextLength() + 20}px`);
  }
}

/**
 * Journeys plays by itself, hover or not (locked 4 December): the cursors move and Milo asks his question, it holds a
 * moment, everything drifts back, then it rests five seconds. One loop for the panel's life; each run plays on whichever
 * Journeys tile is drawn then (`find`), as the panel draws its screens again and again.
 */
const RUN = 3200, BACK = 700, REST = 5000;
let playing = false;
/** Whether a run is on now: a tile drawn mid-run starts in it, so a redraw doesn't snap the cursors home. */
export let journeysRunning = false;
export function playJourneys(find) {
  // Only where it can be seen: a page without matchMedia (the tests' stand-in DOM) never starts it.
  if (playing || typeof matchMedia !== 'function') return;
  playing = true;
  const run = () => {
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
      journeysRunning = true;
      find()?.classList.add('run');
      setTimeout(() => { journeysRunning = false; find()?.classList.remove('run'); }, RUN);
    }
    setTimeout(run, RUN + BACK + REST);
  };
  setTimeout(run, 1200);
}

/** Focus check's box before a pick: a pointer about to press what is framed. */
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
