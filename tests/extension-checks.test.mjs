// What the signed-out checks put on the page and in their cards: picking (content/select.js), Focus check and Heat map
// over the page, and the cards of Slop check and Align check (walks/panel/issue-cards.js). The panel's side is in
// extension-popup.test.mjs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

import { smallPage } from './lib/small-dom.mjs';

const read = (file) => readFileSync(new URL(`../extension/${file}`, import.meta.url), 'utf8');
const plain = (value) => JSON.parse(JSON.stringify(value));

/** A page with a check's scripts in it and the panel's port open: `told` is what the panel was sent, `say` sends to the page. */
function overPage(name, files, { globals, ...options } = {}) {
  const ear = {};
  const sent = [];
  const on = (type) => ({ addListener(callback) { (ear[type] ??= []).push(callback); } });
  const page = smallPage({ ...options, globals: { ...globals, chrome: { runtime: { onConnect: on('connect'), onMessage: on('message'), async sendMessage(message) { sent.push(message); } } } } });
  for (const file of files) page.run(read(file));
  const told = [];
  const port = { name, postMessage: (message) => told.push(plain(message)), onMessage: on('say'), onDisconnect: on('drop') };
  return Object.assign(page, {
    told, sent,
    connect() { for (const callback of ear.connect) callback(port); },
    say: (message) => ear.say.at(-1)(message),
    drop: () => ear.drop.at(-1)(),
    ask: async (message) => { let answer; for (const callback of ear.message) callback(message, {}, (said) => { answer = said; }); await page.wait(60); return answer && plain(answer); },
    host: () => page.html.children.find((node) => node.localName.startsWith('impeccable-')) ?? null,
    frame: (cls) => { const mark = page.html.children.find((node) => node.localName.startsWith('impeccable-')).drawn.querySelector(`section.${cls}`); return mark.hidden ? null : mark.lastChild.textContent; },
    click: (target) => ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click'].map((type) => page.fire(target, type)),
  });
}

/* ------------------------------ picking ------------------------------ */

const FOCUS = ['content/select.js', 'content/focus-overlay.js'];
function shop(page) {
  const main = page.add('main', { box: [1000, 800] });
  return {
    main,
    title: page.add('h1', { in: main, text: 'Lamps for late rooms', box: [20, 80, 600, 60] }),
    buy: page.add('button', { in: main, text: 'See the lamps', class: 'buy', box: [20, 200, 140, 44], css: { color: 'rgb(255, 255, 255)', backgroundColor: 'rgb(17, 34, 51)' } }),
  };
}

test('Focus check picks what is clicked, keeps the press from the page, and takes it back at Esc', () => {
  const page = overPage('impeccable-focus', FOCUS);
  const { title, buy } = shop(page);
  let pressed = 0;
  buy.addEventListener('click', () => { pressed += 1; });
  page.connect();
  page.say({ view: 'squint', tones: [70, 160] });
  page.fire(title, 'pointermove', { clientX: 30, clientY: 90 });
  assert.deepEqual([page.frame('over'), page.frame('set')], ['Heading: Lamps for late rooms', null]);
  page.click(buy);
  assert.deepEqual([pressed, page.frame('over'), page.frame('set')], [0, null, 'Button: See the lamps']);
  assert.deepEqual(page.told, [{ look: 'squint', pick: { kind: 'Button', text: 'See the lamps', selector: 'button.buy', now: '140 × 44px, 16px text, weight 400, #ffffff on #112233' } }]);
  page.fire(buy, 'click', { isTrusted: false });
  assert.deepEqual([pressed, page.told.length], [1, 1], 'a click the page made up is the page’s');
  page.fire(title, 'keydown', { key: 'Escape' });
  assert.deepEqual([page.told.at(-1), page.frame('set')], [{ look: 'squint' }, null]);
  // Notan is about buttons and links alone.
  page.say({ view: 'notan' });
  page.click(title);
  assert.equal(page.told.length, 2);
  page.click(buy);
  assert.equal(page.told.at(-1).look, 'notan');
  // The page as it is has its clicks back.
  page.say({ view: null });
  page.click(buy);
  assert.deepEqual([pressed, page.frame('set')], [2, null]);
  page.drop();
  assert.deepEqual([page.host(), page.heard('click')], [null, 0]);
});

test('a pick goes when its element or its page does, and stays through a move of the #fragment', async () => {
  const page = overPage('impeccable-focus', FOCUS);
  const { buy, title } = shop(page);
  page.connect();
  page.say({ view: 'squint' });
  page.click(buy);
  page.context.location.hash = '#lamps';
  await page.wait(600);
  assert.equal(page.told.length, 1);
  buy.remove();
  await page.wait(300);
  assert.deepEqual(page.told.at(-1), { look: 'squint' });
  page.click(title);
  page.context.location.pathname = '/about';
  await page.wait(300);
  assert.deepEqual([page.told.length, page.told.at(-1)], [4, { look: 'squint' }]);
});

/* ------------------------------ the tag on a dark website ------------------------------ */

const DARK = { backgroundColor: 'rgb(16, 17, 20)', color: 'rgb(238, 238, 238)' };
const LIGHT = { backgroundColor: 'rgb(255, 255, 255)' };
const full = { box: [1000, 2000] };
/** Whether the tag over what is pointed at is the light one, for a page `make` builds. `at`: what it points at. */
function tag(check, make) {
  const heat = check === 'impeccable-heat';
  const page = overPage(check, heat ? HEAT : FOCUS);
  page.body.box = [1000, 2000];
  const at = make(page) ?? page.add('h1', { text: 'Hello', box: [20, 80, 600, 60] });
  page.connect();
  page.say(heat ? { on: true } : { view: 'squint' });
  const look = () => { page.fire(page.body, 'pointermove', { clientX: 1, clientY: 1 }); page.fire(at, 'pointermove', { clientX: 30, clientY: 90 }); return page.host().drawn.querySelector('section.over').classList.contains('dark'); };
  return { page, look };
}
const HEAT = ['content/views-overlay.js', 'content/select.js', 'content/heat-overlay.js'];
for (const check of ['impeccable-focus', 'impeccable-heat']) {
  for (const [name, dark, make] of [
    ['a page with no background of its own', false, () => {}],
    ['a light page with a dark first section', false, (page) => { page.add('section', { css: DARK, box: [1000, 500] }); }],
    ['a dark body', true, (page) => { page.body.css = DARK; }],
    ['a dark wrapper in a white body', true, (page) => { page.body.css = LIGHT; page.add('div', { css: DARK, ...full }); }],
    ['a dark wrapper inside one with no box', true, (page) => { const app = page.add('div', { css: { display: 'contents' } }); page.add('div', { in: app, css: DARK, ...full }); }],
    ['dark sections one under another', true, (page) => { for (let n = 0; n < 4; n += 1) page.add('section', { css: DARK, box: [1000, 450] }); }],
    ['a dark backdrop pinned behind the page', true, (page) => { page.add('div', { css: { ...DARK, position: 'fixed' }, box: [1000, 800] }); page.add('main', full); }],
    ['a dark gradient', true, (page) => { page.body.css = { backgroundImage: 'linear-gradient(rgb(10, 10, 18), rgb(26, 16, 48))' }; }],
    ['a small dark banner over a light page', false, (page) => { page.add('div', { css: { ...DARK, position: 'fixed' }, box: [1000, 90] }); page.add('main', full); }],
  ]) {
    test(`${check === 'impeccable-heat' ? 'Heat map' : 'Focus check'}’s tag while pointing is ${dark ? 'light' : 'dark'} on ${name}`, () => {
      assert.equal(tag(check, make).look(), dark);
    });
  }
}

test('the tag follows a page that switches its theme, and nothing of ours or a half and half page changes it', async () => {
  const { page, look } = tag('impeccable-focus', (p) => { p.body.css = DARK; });
  assert.equal(look(), true);
  page.add('div', { class: 'impeccable-overlay', css: LIGHT, ...full });
  await page.wait(600);
  assert.equal(look(), true, 'our own marks are not the website');
  const half = page.add('section', { css: LIGHT, box: [1000, 1100] });
  await page.wait(600);
  assert.equal(look(), true, 'about half and half: as it was');
  half.remove();
  page.body.css = LIGHT;
  await page.wait(600);
  assert.equal(look(), false);
  page.body.css = DARK;
  await page.wait(600);
  assert.equal(look(), true);
});

/* ------------------------------ Heat map ------------------------------ */

/** Scores as the core answers them, for a 40 by 40 page in 4 px cells, from a function of the cell. */
const grid = (at) => ({ cell: 4, cols: 10, rows: 10, scores: Buffer.from(Array.from({ length: 100 }, (_, i) => Math.round(at(i % 10, Math.floor(i / 10)) * 255))).toString('base64') });
function heatPage(globals = {}) {
  const page = overPage('impeccable-heat', HEAT, { width: 40, height: 40, globals });
  const buy = page.add('button', { text: 'Buy', class: 'buy', box: [0, 0, 16, 16] });
  const other = page.add('a', { text: 'More', href: '#more', box: [20, 20, 8, 8] });
  page.connect();
  page.say({ on: true });
  // A quarter of the button is as strong as can be, the rest is nothing.
  const scores = grid((x, y) => (x < 2 && y < 2 ? 1 : 0));
  const work = async (answer = scores) => { const { shot } = await page.ask({ action: 'heat-prepare' }); await page.ask({ action: 'views-ready' }); return page.ask({ action: 'heat-scores', shot, grid: answer }); };
  const colors = () => page.host().drawn.querySelector('canvas').classList.contains('on');
  return { page, buy, other, scores, work, colors };
}

test('Heat map colors what stands out, leaves the rest clear, and scores a thing by its strongest quarter', async () => {
  const { page, buy, other, work, colors } = heatPage();
  assert.equal(colors(), false, 'nothing before it is worked out');
  assert.deepEqual([await work(), colors()], [{ ok: true }, true]);
  const { data } = page.host().drawn.querySelector('canvas').image;
  assert.deepEqual([[...data.slice(0, 3)], data[3] > 180, data[4 * 50 + 3]], [[246, 32, 56], true, 0]);
  page.fire(buy, 'pointermove', { clientX: 2, clientY: 2 });
  assert.deepEqual(page.told.at(-1), { over: { t: 1, color: [246, 32, 56] } });
  page.click(buy);
  const { pick } = page.told.find((message) => message.pick);
  assert.deepEqual([pick.kind, pick.text, pick.selector, pick.t], ['Button', 'Buy', 'button.buy', 1]);
  page.click(other);
  assert.deepEqual(page.told.filter((message) => message.pick).map(({ pick: { text, t } }) => [text, t]), [['Buy', 1], ['More', 0]]);
  page.drop();
  assert.equal(page.host(), null, 'the panel letting go takes it all off');
});

test('Heat map never shows old colors: they go as the page scrolls, a late answer is dropped, and the panel is told when it rests', async () => {
  const { page, scores, work, colors } = heatPage();
  await work();
  const { shot } = await page.ask({ action: 'heat-prepare' });
  page.fire(page.document.documentElement, 'scroll', { target: page.document });
  assert.equal(colors(), false, 'off at once');
  assert.deepEqual([await page.ask({ action: 'heat-scores', shot, grid: scores }), colors()], [{ ok: false }, false]);
  await page.wait(250);
  assert.deepEqual(page.sent.map(({ action }) => action), ['views-moved']);
  assert.deepEqual([await work(), colors()], [{ ok: true }, true]);
});

/** The browser's account of a page pinched larger on a trackpad: `to` pinches it, and says so to who listens. */
function pinching() {
  const heard = new Set();
  const view = { scale: 1, offsetLeft: 0, offsetTop: 0, addEventListener: (_, callback) => heard.add(callback), removeEventListener: (_, callback) => heard.delete(callback) };
  return { view, heard, to(scale, offsetLeft, offsetTop) { Object.assign(view, { scale, offsetLeft, offsetTop }); for (const callback of heard) callback({ type: 'resize', target: view }); } };
}

// Catches the colors landing beside the things they are of: Chrome captures only what is seen of a pinched page.
test('with the page pinched larger, Heat map colors and scores the part that is seen, and again as that changes', async () => {
  const pinch = pinching();
  const { page, buy, other, work, colors } = heatPage({ visualViewport: pinch.view });
  await work();
  assert.equal(colors(), true);
  pinch.to(2, 20, 16);
  assert.equal(colors(), false, 'the old colors go at once');
  await page.wait(250);
  assert.deepEqual(page.sent.map(({ action }) => action), ['views-moved']);
  const { left, top, width, height } = await page.ask({ action: 'heat-prepare' });
  assert.deepEqual({ left, top, width, height }, { left: 20, top: 16, width: 20, height: 20 });
  // What is seen is 20 by 20, 5 cells each way. The link, at 20, 20 in the page, is a cell down in it; the button is out of sight.
  await work({ cell: 4, cols: 5, rows: 5, scores: Buffer.from(Array.from({ length: 25 }, (_, i) => (i % 5 < 2 && [1, 2].includes(Math.floor(i / 5)) ? 255 : 0))).toString('base64') });
  assert.match(page.host().drawn.querySelector('canvas').style.cssText, /^left:20px;top:16px;width:20px;height:20px/);
  page.click(other);
  page.click(buy);
  assert.deepEqual(page.told.filter((message) => message.pick).map(({ pick }) => [pick.text, pick.t]), [['More', 1]]);
  page.drop();
  await page.ask({ action: 'views-clear' });
  assert.equal(pinch.heard.size, 0);
});

test('a click while Heat map is worked out again is heard with its score once there is one', async () => {
  const { page, buy, work } = heatPage();
  page.click(buy);
  assert.equal(page.told.some((message) => message.pick), false);
  await work();
  assert.deepEqual(page.told.filter((message) => message.pick).map(({ pick }) => [pick.text, pick.t]), [['Buy', 1]]);
});

test('Show original page gives the page its clicks back and keeps the pick', async () => {
  const { page, buy, work, colors } = heatPage();
  let pressed = 0;
  buy.addEventListener('click', () => { pressed += 1; });
  await work();
  page.click(buy);
  page.say({ on: false });
  page.click(buy);
  assert.deepEqual([pressed, colors(), page.frame('set')], [1, false, null]);
  page.say({ on: true });
  assert.deepEqual([colors(), page.frame('set'), page.told.some((message) => message.pick === null)], [true, 'Button: Buy', false]);
});

// The same for Align check's close-up, which shows a part of what Chrome captured.
test('with the page pinched larger, Align check’s close-up is of the thing that is off', async () => {
  const page = smallPage({ globals: { visualViewport: { scale: 2, offsetLeft: 100, offsetTop: 50 } } });
  page.run(read('content/align-overlay.js'));
  const align = page.context.__impeccableAlign;
  const box = { x: 200, y: 150, w: 100, h: 40 };
  align.showCheck({ optical: [{ check: 'optical.icon-text', subject: { box }, measure: { value: 2 } }] });
  const at = align.prepare(0);
  await page.wait(200);
  assert.deepEqual(plain(await at), { scrollX: 100, scrollY: 50, width: 500 });
  // A capture 1000 wide of those 500: the gap, at 300, 170 in the page, is at 400, 240 in it, shown 1.5 times as large mid-glass.
  align.focus(0, { ...await at, dataUrl: 'data:,', imageWidth: 1000 });
  const glass = page.html.children.find((node) => node.drawn)?.drawn.querySelector('.loupe');
  assert.deepEqual([glass.style.backgroundSize, glass.style.backgroundPosition], ['1500px auto', `${84 - 400 * 1.5}px ${84 - 240 * 1.5}px`]);
});

const MARKS = ['content/select.js', 'content/align-marks.js', 'content/align-overlay.js'];
/** Align check's marks on a page 4000 tall: a title 4px too far left, and a button 3px too far right far down it. */
function marked({ rows, ...globals } = {}) {
  const went = [];
  const page = overPage('', [], { globals: { ...globals, scrollTo: ({ top }) => { went.push(top); page.context.scrollY = top; }, NodeFilter: {} } });
  Object.assign(page.document, { createTreeWalker: () => ({ nextNode: () => null }), createRange: () => ({}) });
  page.html.scroll = { width: 1000, height: 4000 };
  for (const file of MARKS) page.run(read(file));
  const at = (y, value) => ({ check: 'align.left', subject: { selector: 'h2', box: { x: 100, y, w: 300, h: 40 }, at: 100 }, anchor: { box: { x: 100 - value, y: y + 60, w: 300, h: 40 }, at: 100 - value }, fix: { px: Math.abs(value), direction: value > 0 ? 'left' : 'right' }, measure: { value } });
  const align = page.context.__impeccableAlign;
  align.showCheck({ align: rows ?? [at(200, -4), at(3000, 3)] }, '', true);
  const layers = () => page.html.children.find((node) => node.localName === 'impeccable-align-marks')?.drawn.children.slice(1, 6);
  return { page, align, went, at, layers, words: (layer) => layers()[layer].querySelectorAll('.lab').map((each) => each.textContent), list: (without = []) => page.ask({ action: 'align-marks', without }) };
}

test('Align check marks each thing that is off in its card’s words, with no mark for one removed, and short tags past 14', async () => {
  const h = marked();
  assert.deepEqual(h.words(0), [], 'nothing before the panel says what is on its list');
  await h.list();
  assert.deepEqual(h.words(0), ['4px too far left', '3px too far right']);
  await h.list([0]);
  assert.deepEqual(h.words(0), ['3px too far right']);
  const many = marked({ rows: Array.from({ length: 15 }, (_, i) => h.at(100 + i * 200, 3)) });
  await many.list();
  assert.deepEqual(new Set(many.words(0)), new Set(['← 3px']));
});

test('pointing at a miss never scrolls the page: one out of view says which way it is, and selecting it goes there', async () => {
  const h = marked();
  await h.list();
  const prepare = async (index, as) => { const going = h.align.prepare(index, as); await h.page.wait(200); return plain(await going); };
  assert.deepEqual([await prepare(1, 'peek'), h.went, h.words(3)], [{ done: true }, [], ['Further down the page ↓']]);
  const at = await prepare(0, 'peek');
  assert.deepEqual([at, h.layers().map((layer) => layer.classList.contains('away'))], [{ scrollX: 0, scrollY: 0, width: 1000 }, [true, true, true, true, false]], 'our marks are out of the capture');
  h.align.focus(0, null, 'peek');
  assert.deepEqual([h.words(3), h.words(2)], [[], ['4px too far left']]);
  await prepare(1, 'held');
  assert.equal(h.went.length, 1);
});

test('a mark pointed at or pressed on the page tells the panel which', async () => {
  const h = marked();
  await h.list();
  const [edge] = h.layers()[4].children;
  h.page.fire(edge, 'pointerenter');
  h.page.fire(edge, 'click');
  h.page.fire(edge, 'click', { isTrusted: false });
  h.page.fire(edge, 'pointerleave');
  assert.deepEqual(plain(h.page.sent), [{ action: 'align-point', index: 0 }, { action: 'align-point', index: 0, pick: true }, { action: 'align-point', index: null }]);
});

/* ------------------------------ Slop check on the page ------------------------------ */

/** A scanned page with `found`, `[element, ...[rule, detail]]` each, its outlines drawn by a stand-in for overlay.js. */
async function outlined(found) {
  const page = smallPage();
  const sent = [];
  let hear;
  const nodes = found(page);
  const overlays = [];
  const groups = nodes.map(([, ...its], i) => ({ el: i + 1, findings: its.map(([type, detail]) => ({ type, detail })) }));
  const serialized = nodes.map(([el, ...its]) => ({ selector: `#${el.id}`, findings: its.map(([type, detail]) => ({ type, detail: `${detail}, from a widget` })) }));
  const answers = { antipatterns: { antipatterns: [] }, 'scan-start': { stage: 'findings', groups, serialized }, 'scan-continue': { done: true } };
  Object.assign(page.context.window, {
    __impeccableSnapshot: { capture: () => ({ json: '{}', elements: [null, ...nodes.map(([el]) => el)], stats: {} }), visualIO: () => ({}) },
    __impeccableCreateOverlay: () => ({
      overlays, TYPE_LABELS: {}, setFirstScanDone() {}, unspotlight() {}, clearOverlays() { for (const { _targetEl } of overlays.splice(0)) delete _targetEl._impeccableOverlay; },
      highlight(el, its) {
        if (el._impeccableOverlay) overlays.splice(overlays.indexOf(el._impeccableOverlay), 1);
        const outline = page.document.createElement('div');
        const label = page.document.createElement('div');
        label.append(...(its.length > 1 ? ['b', 'b'].map((tag) => page.document.createElement(tag)) : []), Object.assign(page.document.createElement('span'), { textContent: its[0].type }));
        Object.assign(outline, { _targetEl: el, _labelEl: label, hovers: true, _cleanup() { outline.hovers = false; } });
        el._impeccableOverlay = outline;
        overlays.push(outline);
      },
    }),
  });
  Object.assign(page.context, { chrome: { runtime: { onMessage: { addListener(callback) { hear = callback; } }, async sendMessage(message) { sent.push(message); return answers[message.action]; } } } });
  page.run(read('content/content-script.js'));
  const say = async (message) => { hear(message, {}, () => {}); await page.wait(50); };
  await say({ action: 'scan', scanId: 'one' });
  /** The page scrolls to the first element, whose contrast waited for that: every finding is sent again, `names` its elements' selectors now. */
  const scroll = async (names) => {
    Object.assign(page.context.window.__impeccableSnapshot, { queryAll: () => [nodes[0][0]], idOf: (el) => nodes.findIndex(([node]) => node === el) + 1 });
    page.context.IntersectionObserver = class { constructor(seen) { this.seen = seen; } observe(target) { this.seen([{ isIntersecting: true, target }]); } unobserve() {} disconnect() {} };
    Object.assign(answers, { 'scan-start': { ...answers['scan-start'], stage: 'visual', added: [1, 2], lazy: [{ selector: '#card' }] }, 'prepare-rule-core': { ok: true },
      'analyze-candidate': { el: 1, groups: plain(groups), serialized: serialized.map((item, i) => ({ ...item, selector: names[i] })) } });
    await say({ action: 'scan', scanId: 'two' });
    await page.wait(50);
  };
  return { page, say, sent, scroll, el: (i) => nodes[i][0], shown: () => overlays.filter((each) => each.style.visibility !== 'hidden').map((each) => [each._targetEl.id, each._labelEl.lastChild.textContent, each.hovers]),
    point: (target, x = 500, y = 500) => { const n = sent.length; page.fire(target, 'pointermove', { clientX: x, clientY: y }); return plain(sent.slice(n).filter((m) => m.action === 'page-pointed')).map(({ selector, type }) => (type ? [selector, type] : null)); } };
}
const nested = (page) => { const card = page.add('div', { id: 'card' }); return [[card, ['nested-cards', 'a']], [page.add('p', { id: 'note', in: card }), ['low-contrast', '2:1'], ['tiny-text', '9px']]]; };

test('a finding removed after its element’s name changed and the page scrolled loses its outline', async () => {
  const h = await outlined(nested);
  await h.say({ action: 'slop-cards', without: [] });
  await h.scroll(['#card', 'p.is-in']);
  assert.equal(h.sent.filter((m) => m.action === 'findings').at(-1).findings[1].selector, 'p.is-in');
  assert.equal(h.shown().length, 2);
  await h.say({ action: 'slop-cards', without: [['p.is-in', 'low-contrast', '2:1, from a widget'], ['p.is-in', 'tiny-text', '9px, from a widget']] });
  assert.deepEqual(h.shown().map(([id]) => id), ['card']);
});

test('a scan’s outlines show on a page where another copy of the extension had put its own away, and a copy cut off by an update takes its own along', async () => {
  const page = smallPage();
  const told = [];
  /** A copy of the extension in the page: its own globals, its own worker, the same document. */
  const copy = (id) => {
    const one = { outlines: 0, chrome: { runtime: { id, onMessage: { addListener(callback) { one.hear = callback; } }, async sendMessage(message) { if (message.action === 'overlays-toggled') told.push([id, message.visible]); return message.action === 'antipatterns' ? { antipatterns: [] } : { done: true }; } } } };
    one.window = { addEventListener() {}, __impeccableSnapshot: { capture: () => ({ json: '{}', elements: [null], stats: {} }), visualIO: () => ({}) },
      __impeccableCreateOverlay: () => { one.outlines = 1; return { overlays: [], clearOverlays() {}, unspotlight() {}, remove() { one.outlines = 0; page.body.classList.remove('impeccable-hidden'); } }; } };
    page.context.one = one;
    page.run(`(({ chrome, window }) => {${read('content/content-script.js')}\n})(one)`);
    one.say = async (message) => { one.hear(message, {}, () => {}); await page.wait(50); };
    return one;
  };
  const hidden = () => page.body.classList.contains('impeccable-hidden');
  const before = copy('ours');
  await before.say({ action: 'scan', scanId: 'one' });
  await before.say({ action: 'set-overlays', visible: false });
  assert.deepEqual([hidden(), before.outlines], [true, 1]);
  const other = copy('another');
  await other.say({ action: 'scan', scanId: 'two' });
  assert.deepEqual([hidden(), before.outlines], [false, 1], 'a copy that still has its worker keeps its outlines');
  await before.say({ action: 'scan', scanId: 'three' });
  assert.deepEqual([hidden(), told.at(-1)], [true, ['ours', false]], 'put away by the person, they stay so, and the panel is told');
  delete before.chrome.runtime.id; // the extension was updated
  const after = copy('ours');
  assert.deepEqual([hidden(), before.outlines, other.outlines], [false, 0, 1]);
  page.body.classList.add('impeccable-hidden'); // left by a version that didn't
  await after.say({ action: 'scan', scanId: 'four' });
  assert.deepEqual([hidden(), told.at(-1)], [false, ['ours', true]]);
});

test('with Slop check’s cards open, the innermost finding pointed at on the page is told once, by the name its label shows', async () => {
  const h = await outlined(nested);
  assert.deepEqual([h.point(h.el(1)), h.shown().map(([, , hovers]) => hovers)], [[], [true, true]], 'nothing changes without the cards');
  await h.say({ action: 'slop-cards', without: [] });
  assert.deepEqual(h.shown().map(([, , hovers]) => hovers), [false, false], 'its label keeps its name');
  assert.deepEqual([h.point(h.el(1)), h.point(h.el(1)), h.point(h.el(0)), h.point(h.page.body), h.point(h.page.body)], [[['#note', 'low-contrast']], [], [['#card', 'nested-cards']], [null], []]);
  const label = h.el(1)._impeccableOverlay._labelEl;
  label.lastChild.textContent = 'tiny-text'; // its arrow was pressed
  label.box = [10, 10, 80, 20];
  assert.deepEqual(h.point(h.page.body, 20, 20), [['#note', 'tiny-text']], 'the label itself, which lets the pointer through');
  h.page.body.classList.add('impeccable-hidden');
  assert.deepEqual(h.point(h.el(0)), [null], 'nothing with the outlines put away');
  await h.say({ action: 'set-overlays', visible: false });
  assert.deepEqual(h.shown().map(([, , hovers]) => hovers), [true, true]);
});

test('a finding removed from Slop check’s list loses its outline, or its name on one that has others, until put back', async () => {
  const h = await outlined(nested);
  const names = () => h.shown().map(([id, name]) => `${id} ${name}`).sort();
  const off = [['#card', 'nested-cards', 'a, from a widget'], ['#note', 'low-contrast', '2:1, from a widget']];
  await h.say({ action: 'slop-cards', without: off });
  assert.deepEqual([names(), h.point(h.el(0)), h.point(h.el(1))], [['note tiny-text'], [], [['#note', 'tiny-text']]]);
  await h.say({ action: 'scan', scanId: 'two' });
  assert.deepEqual(names(), ['note tiny-text'], 'nor after a rescan');
  await h.say({ action: 'slop-cards', without: [] });
  assert.deepEqual(names(), ['card nested-cards', 'note low-contrast']);
});

/* ------------------------------ the cards ------------------------------ */

function cardsPage(kind) {
  const page = smallPage();
  for (const file of ['shared/findings-report.js', 'shared/findings-list.js', 'walks/panel/issue-words.js', 'walks/panel/issue-cards.js']) page.run(read(file));
  const all = page.context.ImpeccableIssueCards;
  const cards = kind ? all.create(kind) : all;
  const list = page.add('div');
  const did = [];
  const on = { onLight: (selector, as) => did.push(selector ? [as, selector] : 'dark'), onCopy: async (rule, whole) => { did.push(['copy', rule, whole]); return true; }, onRule: (rule, off) => did.push([off ? 'off' : 'on', rule]), describe: () => 'Its own description' };
  const card = (key) => list.querySelector(`[data-card="${key}"]`);
  return { page, list, did, card, draw: (found, off = []) => cards.render(list, found, off, on), letGo: cards.letGo, on, cards, removed: all.removed,
    press: (key, act, nth = 0) => { const target = card(key).querySelectorAll(`[data-a=${act}]`)[nth]; page.fire(target, 'click'); return target; } };
}
const issue = (type, selector, more = {}) => ({ selector, findings: [{ type, name: type === 'low-contrast' ? 'Low contrast text' : type, category: 'quality', detail: '2:1' }], ...more });

test('Slop check’s cards: one a rule, opening to its places; pointing lights one, Show keeps it, and pressing again lets go', async () => {
  const h = cardsPage();
  h.draw([issue('low-contrast', 'p.note'), issue('low-contrast', 'a.more'), issue('tiny-text', 'small')]);
  assert.deepEqual(h.list.querySelectorAll('.issue').map((li) => [li.dataset.card, li.querySelector('.fl-n').textContent, li.classList.contains('open')]), [['low-contrast', '2', false], ['tiny-text', '', false]]);
  h.press('low-contrast', 'open');
  assert.equal(h.card('low-contrast').classList.contains('open'), true);
  h.page.fire(h.card('low-contrast'), 'pointerover', { clientX: 5, clientY: 5 });
  assert.deepEqual(h.did, [], 'crossing the list moves nothing');
  await h.page.wait(200);
  assert.deepEqual(h.did, [['peek', 'p.note']]);
  h.press('low-contrast', 'num', 1);
  assert.deepEqual([h.did.at(-1), h.card('low-contrast').querySelector('[data-a=show]').getAttribute('aria-pressed')], [['held', 'a.more'], 'true']);
  h.press('low-contrast', 'num', 1);
  assert.deepEqual(h.did.at(-1), ['peek', 'a.more']);
  h.letGo();
  assert.equal(h.did.at(-1), 'dark');
});

test('Slop check’s cards keep what is open, and the place selected, as a scan finds more', () => {
  const h = cardsPage();
  h.draw([issue('low-contrast', 'p.note'), issue('low-contrast', 'a.more')]);
  h.press('low-contrast', 'open');
  h.press('low-contrast', 'num', 0);
  const before = h.card('low-contrast');
  h.draw([issue('low-contrast', 'h2'), issue('low-contrast', 'p.note'), issue('low-contrast', 'a.more')]);
  assert.equal(h.card('low-contrast'), before);
  assert.deepEqual([before.classList.contains('open'), before.querySelectorAll('[data-a=num]').map((each) => each.getAttribute('aria-pressed'))], [true, ['false', 'true', 'false']]);
  h.draw([issue('tiny-text', 'small')]);
  assert.deepEqual([h.card('low-contrast'), h.did.at(-1)], [null, 'dark'], 'a card that goes takes its light with it');
});

test('a Slop check card’s dots copy it and turn its rule off, which leaves it standing with Undo', async () => {
  const h = cardsPage();
  const found = [issue('low-contrast', 'p.note')];
  h.draw(found);
  const menu = () => h.card('low-contrast').querySelector('.menu');
  h.press('low-contrast', 'menu');
  h.page.fire(menu().querySelector('[data-a=copy]'), 'click');
  await h.page.wait(1300);
  assert.deepEqual([h.did.at(-1), menu()], [['copy', 'low-contrast', false], null]);
  h.press('low-contrast', 'menu');
  h.page.fire(menu().querySelector('[data-a=off]'), 'click');
  h.draw(found, ['low-contrast']);
  assert.deepEqual([h.did.at(-1), h.card('low-contrast').classList.contains('off'), h.card('low-contrast').querySelector('.gone').textContent], [['off', 'low-contrast'], true, 'Low contrast text is off for every site.Undo']);
  h.press('low-contrast', 'undo');
  assert.deepEqual(h.did.at(-1), ['on', 'low-contrast']);
});

test('every drawing Slop check has is a pair with its words, for a rule of the detector’s', () => {
  const page = smallPage();
  page.run(read('walks/panel/issue-words.js'));
  const rules = new Set(JSON.parse(readFileSync(new URL('../crates/live/assets/antipatterns.json', import.meta.url), 'utf8')).map(({ id }) => id));
  for (const [type, { draw, now, gain }] of Object.entries(page.context.ImpeccableIssueWords)) {
    assert.ok(rules.has(type), `${type} is a rule`);
    if (draw) assert.deepEqual([type, draw.length, !!now, !!gain, /—/.test(now + gain)], [type, 2, true, true, false]);
  }
});

test('Align check’s cards: its first is open, a part with nothing found says so, and the menu has no rule to turn off', () => {
  const h = cardsPage({
    heads: ['Now', 'Better'], where: 'On your page', pick: 'Point at one', words: { side: { draw: ['<path/>', '<path/>'], now: 'Off.', gain: 'On.' } },
    group: (rows) => [{ key: 'alignment', label: 'Edges', count: rows.length, none: '', rules: [{ type: 'side', name: 'A little too far left', items: rows.map((selector) => ({ selector, label: `4px off: ${selector}` })) }] }, { key: 'optical', label: 'Icons', count: 0, none: 'Your icons look right', rules: [] }],
  });
  h.draw(['h2', 'p']);
  assert.equal(h.card('side').classList.contains('open'), true);
  assert.deepEqual(h.list.querySelectorAll('section').map((group) => [group.querySelector('h3').textContent, group.querySelector('.fl-none')?.textContent ?? null]), [['Edges 2', null], ['Icons', 'Your icons look right']]);
  h.press('side', 'num', 1);
  assert.deepEqual([h.did.at(-1), h.card('side').querySelector('.whr').textContent], [['held', 'p'], 'On your page4px off: p']);
  h.press('side', 'menu');
  assert.deepEqual(h.card('side').querySelectorAll('.menu [data-a]').map((each) => each.dataset.a), ['copy']);
});

test('a finding pointed at on the page opens its card on it, in place of the last one opened so, and lights nothing', async () => {
  const h = cardsPage();
  h.draw([issue('low-contrast', 'p.note'), issue('low-contrast', 'a.more'), issue('tiny-text', 'small'), issue('side-tab', 'div')]);
  const open = () => h.list.querySelectorAll('.issue').filter((li) => li.classList.contains('open')).map((li) => li.dataset.card);
  const point = async (type, selector, ms = 200) => { h.cards.reveal(type, (item) => item.selector === selector); await h.page.wait(ms); };
  h.press('side-tab', 'open');
  await point('tiny-text', 'small', 100);
  await point('low-contrast', 'a.more');
  assert.deepEqual([open(), h.card('low-contrast').querySelectorAll('.peek').map((each) => each.textContent)], [['low-contrast', 'side-tab'], ['2']], 'crossing one opens nothing');
  await point(undefined);
  assert.deepEqual(open(), ['low-contrast', 'side-tab'], 'it stays, to be read');
  await point('tiny-text', 'small');
  await point('side-tab', 'div');
  await point('low-contrast', 'p.note');
  assert.deepEqual([open(), h.did, h.page.document.activeElement === h.page.body], [['low-contrast', 'side-tab'], [], true], 'one the person opened stays');
});

test('a card’s dots take one finding off the list, or all of them, and the focus goes to the next', async () => {
  const h = cardsPage();
  let found = [issue('low-contrast', 'p.note'), issue('low-contrast', 'a.more'), issue('tiny-text', 'small')];
  const ran = [];
  h.on.remove = { words: { ask: 'Did we get this wrong?', one: 'Remove it', all: (n) => `Remove all ${n}` }, rest: () => null,
    async run(items, type) { ran.push([type, items.map((item) => item.selector)]); found = found.filter((item) => !items.some(({ selector }) => selector === item.selector)); h.draw(found); } };
  h.draw(found);
  const offers = (key) => { h.press(key, 'menu'); const all = h.card(key).querySelectorAll('[data-a=remove]'); return all.map((each) => each.textContent); };
  assert.deepEqual(offers('low-contrast'), ['Remove all 2'], 'a closed card shows none of its places');
  h.press('low-contrast', 'menu');
  h.press('low-contrast', 'open');
  assert.deepEqual(offers('low-contrast'), ['Remove it', 'Remove all 2']);
  h.press('low-contrast', 'remove');
  await h.page.wait(0);
  assert.deepEqual([plain(ran.at(-1)), h.page.document.activeElement === h.card('low-contrast').querySelector('.tog')], [['low-contrast', ['p.note']], true]);
  assert.deepEqual(offers('low-contrast'), ['Remove it']);
  h.press('low-contrast', 'remove');
  await h.page.wait(0);
  assert.deepEqual([h.card('low-contrast'), h.page.document.activeElement === h.card('tiny-text').querySelector('.tog')], [null, true]);
});

/** Slop check's box with its real cards, on one page's `found`; `stored` is the browser's storage. */
async function slopBox(found, stored = {}) {
  const page = smallPage();
  const sent = [];
  const copied = [];
  let hear;
  const root = page.add('section', { id: 'panel-scan', 'data-auto': 'yes' });
  for (const [, id] of read('popup/popup.js').matchAll(/const \w+ = document\.getElementById\('([\w-]+)'\)/g)) if (id !== 'panel-scan') page.add('div', { id, in: root });
  const clean = page.add('p', { class: 'scan-clean', text: 'Nothing found on this page.', in: root });
  page.document.getElementById = (id) => page.document.querySelector(`#${id}`);
  const tab = { id: 7, url: 'https://tidy.example/prices', status: 'complete', windowId: 1 };
  const area = { async get(key) { return typeof key === 'string' ? { [key]: stored[key] } : Object.fromEntries(Object.entries(key).map(([name, none]) => [name, stored[name] ?? none])); }, async set(values) { Object.assign(stored, plain(values)); } };
  Object.assign(page.context, { URL, URLSearchParams, navigator: { clipboard: { async writeText(text) { copied.push(text); } } }, fetch: async () => { throw new Error('none'); },
    chrome: { storage: { local: area, sync: area }, tabs: { query: async () => [tab], onUpdated: { addListener() {} } },
      runtime: { getURL: (file) => file, onMessage: { addListener(callback) { hear = callback; } }, sendMessage(message, reply) { sent.push(message); if (message.action === 'get-state') reply({ findings: found, url: tab.url, scanComplete: true }); } } } });
  for (const file of ['shared/findings-report.js', 'shared/findings-list.js', 'walks/panel/issue-words.js', 'walks/panel/issue-cards.js']) page.run(read(file));
  page.context.ImpeccableIssueCards.removed.words = { ask: 'Wrong?', one: 'Remove it', all: (n) => `Remove all ${n}`, list: 'Removed', back: 'Put back' };
  page.context.ImpeccableIssueCards.removed.left = 'Nothing left to fix';
  page.run(read('popup/popup.js'));
  await page.wait(0);
  const list = page.document.getElementById('findings-list');
  const press = async (target) => { page.fire(target, 'click'); await page.wait(0); };
  return { page, stored, copied, hear, list, press,
    sees: () => [root.dataset.state, page.document.getElementById('count-number').textContent, list.querySelectorAll('[data-card]').map((li) => li.dataset.card), list.querySelectorAll('.fl-away .gone span').map((each) => each.textContent), clean.textContent],
    without: () => plain(sent.filter((m) => m.action === 'slop-cards').at(-1).without),
    back: (i = 0) => press(list.querySelectorAll('[data-back]')[i]),
    async remove(key) { const card = list.querySelector(`[data-card="${key}"]`); await press(card.querySelector('[data-a=menu]')); await press(card.querySelectorAll('[data-a=remove]').at(-1)); } };
}
const said = (type, selector, detail, more) => ({ selector, findings: [{ type, name: type, category: 'quality', detail }], ...more });

test('a finding removed in Slop check, the whole page’s too, leaves the count, the list, Copy all and the page, until put back', async () => {
  const found = [said('skipped-heading', 'body', 'h2 then h4', { isPageLevel: true }), said('low-contrast', 'p.note', '2:1'), said('tiny-text', 'small', '9px text')];
  const h = await slopBox(found);
  const NONE = 'Nothing found on this page.';
  assert.deepEqual([h.sees(), h.without()], [['found', '3', ['page:skipped-heading', 'low-contrast', 'tiny-text'], [], NONE], []]);
  await h.remove('page:skipped-heading');
  await h.remove('low-contrast');
  assert.deepEqual([h.sees().slice(0, 4), h.without()], [['found', '1', ['tiny-text'], ['skipped-heading', 'low-contrast']], [['body', 'skipped-heading', 'h2 then h4'], ['p.note', 'low-contrast', '2:1']]]);
  await h.press(h.page.document.getElementById('btn-copy-all'));
  assert.match(h.copied[0], /Total findings: 1\n/);
  assert.doesNotMatch(JSON.stringify(h.stored), /tidy|note|h4/, 'neither the address nor the page’s words are kept');
  await h.remove('tiny-text');
  assert.deepEqual(h.sees(), ['clean', '0', [], ['skipped-heading', 'low-contrast', 'tiny-text'], 'Nothing left to fix']);
  assert.equal(h.page.document.activeElement.textContent, 'Put back');
  const back = (await slopBox(found, h.stored));
  assert.deepEqual(back.sees()[3], ['skipped-heading', 'low-contrast', 'tiny-text'], 'remembered the next time');
  await back.back(1);
  assert.deepEqual([back.sees().slice(0, 4), back.without().length], [['found', '1', ['low-contrast'], ['skipped-heading', 'tiny-text']], 2], 'each on its own');
  await back.back();
  await back.back();
  assert.deepEqual([back.sees(), back.without()], [['found', '3', ['page:skipped-heading', 'low-contrast', 'tiny-text'], [], NONE], []]);
});

test('a place removed is under Removed at the end of the list by its rule and its name, which the others keep; Put back there is its own', async () => {
  const h = await slopBox([said('low-contrast', 'p.note', '2:1'), said('low-contrast', 'div > p.note', '2:1'), said('low-contrast', 'a > p.note', '2:1'), said('tiny-text', 'small', '9px text')]);
  const card = () => h.list.querySelector('[data-card="low-contrast"]');
  const focused = () => { const at = h.page.document.activeElement; return at.getAttribute('aria-label') ?? at.textContent; };
  const removeOne = async () => { await h.press(card().querySelector('[data-a=menu]')); await h.press(card().querySelector('[data-a=remove]')); };
  const names = () => card().querySelectorAll('[data-a=num]').map((each) => each.getAttribute('aria-label'));
  await h.press(card().querySelector('[data-a=open]'));
  await removeOne();
  assert.deepEqual([h.sees()[1], names(), h.sees()[3], focused()], ['3', ['1, Note 2', '2, Note 3'], ['low-contrast: Note 1'], '1, Note 2']);
  assert.equal(h.list.children.at(-1).querySelector('.fl-h').textContent, 'Removed');
  await h.remove('tiny-text');
  await removeOne();
  assert.deepEqual([h.sees()[3], h.without().length], [['low-contrast: Note 1', 'low-contrast: Note 2', 'tiny-text'], 3]);
  await h.back(1);
  assert.deepEqual([h.sees()[3], names(), focused()], [['low-contrast: Note 1', 'tiny-text'], ['1, Note 2', '2, Note 3'], 'Put back: tiny-text'], 'the focus goes to the next one');
  await h.remove('low-contrast');
  assert.deepEqual([h.sees()[0], h.sees()[3], focused()], ['clean', ['low-contrast', 'tiny-text'], 'Put back: low-contrast'], 'a rule with none left is one row');
  await h.back(1);
  await h.back();
  assert.deepEqual([h.sees()[1], h.sees()[3], focused()], ['4', [], 'low-contrast, 3 places'], 'with none left there, to its card');
});

test('what is removed on one of an app’s own routes stays on the others, and a section of the page is the same page', async () => {
  const { removed } = (await slopBox([])).page.context.ImpeccableIssueCards;
  const miss = { id: 'side title' };
  for (const check of ['slop', 'align']) {
    await removed.set(check, 'https://tidy.example/#/products', [miss]);
    await removed.set(check, 'https://tidy.example/prices', [miss]);
    assert.deepEqual(['#/products', '#/checkout', '#!products', '', 'prices#faq'].map((at) => [at, removed.has(check, `https://tidy.example/${at}`, miss)]),
      [['#/products', true], ['#/checkout', false], ['#!products', false], ['', false], ['prices#faq', true]]);
  }
});

test('Slop check’s Copy all issues goes when every finding is turned off or removed, and comes back with one', async () => {
  const h = await slopBox([said('low-contrast', 'p.note', '2:1'), said('tiny-text', 'small', '9px text')]);
  const copy = h.page.document.getElementById('btn-copy-all');
  const card = (key) => h.list.querySelector(`[data-card="${key}"]`);
  const turnOff = async (key) => { await h.press(card(key).querySelector('[data-a=menu]')); await h.press(card(key).querySelector('[data-a=off]')); };
  const seen = [];
  const see = () => seen.push([h.sees()[1], copy.hidden]);
  await turnOff('low-contrast'); see();
  await turnOff('tiny-text'); see();
  await h.press(card('tiny-text').querySelector('[data-a=undo]')); see();
  await h.remove('tiny-text'); see(); // one off, the other removed
  await h.press(card('low-contrast').querySelector('[data-a=undo]')); see();
  await h.remove('low-contrast'); see();
  await h.back(); await h.back(); see();
  assert.deepEqual(seen, [['1', false], ['0', true], ['1', false], ['0', true], ['1', false], ['0', true], ['2', false]]);
  assert.match(read('shared/scan.css'), /#btn-copy-all\)\[hidden\] \{ display: none; \}/);
});

test('a rule turned off on a card takes its outlines off the page at once, with nothing left to hide, until Undo', async () => {
  const h = await slopBox([said('skipped-heading', 'body', 'h2 then h4', { isPageLevel: true }), said('low-contrast', 'p.note', '2:1')]);
  const outlines = h.page.document.getElementById('btn-toggle');
  const card = () => h.list.querySelector('[data-card="low-contrast"]');
  const turnOff = async () => { await h.press(card().querySelector('[data-a=menu]')); await h.press(card().querySelector('[data-a=off]')); };
  assert.deepEqual([h.without(), outlines.hidden], [[], false]);
  await turnOff();
  assert.deepEqual([h.without(), outlines.hidden, h.sees().slice(0, 2)], [[['p.note', 'low-contrast', '2:1']], true, ['found', '1']]);
  await h.press(card().querySelector('[data-a=undo]'));
  assert.deepEqual([h.without(), outlines.hidden], [[], false]);
  // The only finding: its card still stands, with Undo.
  const only = await slopBox([said('low-contrast', 'p.note', '2:1')], { disabledRules: ['low-contrast'] });
  assert.deepEqual([only.without(), only.page.document.getElementById('btn-toggle').hidden, only.sees().slice(0, 3)], [[['p.note', 'low-contrast', '2:1']], true, ['found', '0', ['low-contrast']]]);
});

test('a removed finding stays removed when the page is measured again, and another rule or place is another finding', async () => {
  const removedOnce = async (item) => { const h = await slopBox([item]); await h.remove(h.list.querySelector('.issue').dataset.card); return h.stored; };
  const state = async (stored, item) => (await slopBox([item], { ...stored })).sees()[0];
  const contrast = await removedOnce(said('low-contrast', 'a', '4.0:1 (#fff on #7c6cf0)'));
  assert.deepEqual([await state(contrast, said('low-contrast', 'a', '4.4:1 (#fff on #6f5fe8)')), await state(contrast, said('low-contrast', 'b', '4.0:1 (#fff on #7c6cf0)')), await state(contrast, said('tiny-text', 'a', '9px text'))], ['clean', 'found', 'found']);
  const whole = (detail) => said('flat-type', 'body', detail, { isPageLevel: true });
  const page = await removedOnce(whole('Sizes 14px, 15.5px after h2 (and 3 more)'));
  assert.deepEqual([await state(page, whole('Sizes 13px, 15px after h2')), await state(page, whole('Sizes 13px, 15px after h3'))], ['clean', 'found']);
});

test('a removed finding is known again by its place when the page has given its element another class, in both checks', async () => {
  const h = await outlined((page) => nested(page).reverse());
  const note = h.el(0);
  note.append('Ships on Monday');
  const place = async () => { await h.say({ action: 'scan', scanId: 'next' }); return h.sent.filter((m) => m.action === 'findings').at(-1).findings[0].place; };
  const was = await place();
  note.className = 'is-in';
  note.before(h.page.document.createElement('div'));
  assert.equal(await place(), was);
  note.before(h.page.document.createElement('p'));
  assert.notEqual(await place(), was);
  // Slop check: gone by either, and put back by either.
  const box = await slopBox([said('tiny-text', 'p.reveal', '9px', { place: 'p 0' })]);
  await box.remove('tiny-text');
  const drifted = await slopBox([said('tiny-text', 'p.is-in', '9px', { place: 'p 0' }), said('tiny-text', 'p.other', '9px', { place: 'p 1' })], box.stored);
  assert.deepEqual([drifted.sees().slice(0, 4), drifted.without()], [['found', '1', ['tiny-text'], ['tiny-text: Is in']], [['p.is-in', 'tiny-text', '9px']]]);
  await drifted.back();
  assert.equal((await slopBox([said('tiny-text', 'p.reveal', '9px', { place: 'p 0' })], drifted.stored)).sees()[1], '1');
  // Align check: the same two, by the same place.
  const misses = (cls) => {
    const { page, align, at } = marked();
    page.context.__impeccablePlaceOf = h.page.context.window.__impeccablePlaceOf;
    page.add('h2', { class: cls, text: 'Prices' });
    return plain(align.showCheck({ align: [{ ...at(200, -4), subject: { ...at(200, -4).subject, selector: `h2.${cls}` } }] }, '', true).rows[0].miss);
  };
  const { removed } = box.page.context.ImpeccableIssueCards;
  await removed.set('align', 'https://tidy.example/', [misses('reveal')]);
  assert.equal(removed.has('align', 'https://tidy.example/', misses('is-in')), true);
  assert.equal(removed.has('align', 'https://tidy.example/', { ...misses('is-in'), off: 8 }), false, 'more than 1px from what it was');
});

test('Slop check opens the card of what the page in front says is pointed at, and of no other page', async () => {
  const h = await slopBox([said('low-contrast', 'p.note', '2:1')]);
  const point = async (id) => { h.hear({ action: 'page-pointed', selector: 'p.note', type: 'low-contrast', detail: '2:1' }, { tab: { id } }); await h.page.wait(200); return h.list.querySelector('.issue').classList.contains('open'); };
  assert.deepEqual([await point(8), await point(7)], [false, true]);
});
