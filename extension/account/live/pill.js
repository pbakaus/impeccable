// Live (REN-2536): the picker and the pill, as Paul picked them (docs/picks/REN-2536-live-controls in pristine). The
// person points at an element of their own page and clicks it; one dark pill under it asks what to change, says it is
// working while a gold light travels the element's outline, flips the variants that pass the check, and copies the one
// kept for their coding agent. Everything Live draws sits in one fixed root (`.impeccable-live`, its own shadow tree),
// so nothing on the page moves, and the page's own measurements leave it out (content-script.js `OWN`).
// A classic script for the content world, loaded after sanitize, edits, capture, render and checks; adds `pill`.
(() => {
  const L = globalThis.ImpeccableLive;
  if (L.pill) { L.pill.start(); return; }

  const ACTIONS = ['polish', 'bolder', 'quieter', 'distill', 'colorize', 'layout', 'delight', 'typeset', 'overdrive'];
  /** The check's reasons (checks.js `verdict`) as the redraw's words. */
  const REASONS = [[/box inside another box/, 'nested-box'], [/border or container/, 'border']];
  const LINES = {
    'not-pro': 'Live needs Impeccable Pro.',
    scope: 'Sign in again to use Live.',
    budget: 'Live is resting until tomorrow.',
    'too-many': 'That’s today’s Live. Back tomorrow.',
    failed: 'Couldn’t draw variants. Try again.',
    copy: 'Couldn’t copy. Try again.',
    insecure: 'Copy works on localhost or https.',
  };
  const lineFor = (why) => LINES[why] ?? LINES.failed;
  const ICON = {
    send: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M8 13V3M3.75 7.25L8 3l4.25 4.25"/></svg>',
    check: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8.5l3 3 6-7"/></svg>',
    cmp: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"><rect x="2" y="3" width="12" height="10" rx="2"/><path d="M8 1.5v13"/></svg>',
    grip: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5"/></svg>',
  };

  const CSS = `
    :host { all: initial !important; position: fixed !important; inset: 0 !important; z-index: 2147483647 !important;
      pointer-events: none !important; contain: strict !important; display: block !important; }
    * { box-sizing: border-box; }
    .ui { --bg: oklch(20% 0 0); --raised: oklch(28% 0 0); --well: oklch(14% 0 0); --text: oklch(95% 0 0);
      --muted: oklch(72% 0 0); --line: oklch(36% 0 0); --gold: oklch(84% .19 80.46); --on-gold: oklch(13% 0 0);
      --shadow: 0 3px 8px rgb(0 0 0 / .16), 0 18px 48px rgb(0 0 0 / .22);
      font: 400 13.5px/1.3 "Albert Sans", "Avenir Next", "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
      color: var(--text); -webkit-font-smoothing: antialiased; letter-spacing: .005em; }
    .ui ::selection { background: oklch(84% .19 80.46 / .35); }
    svg { width: 16px; height: 16px; flex: none; }
    [hidden] { display: none !important; }
    .ring { position: fixed; border: 2px solid var(--gold); border-radius: 12px; transition: opacity .2s;
      box-shadow: 0 0 0 1px rgb(0 0 0 / .22), inset 0 0 0 1px rgb(0 0 0 / .22); }
    .ring.hover { opacity: .8; }
    .run { position: fixed; overflow: visible; }
    .run rect { fill: none; stroke: var(--gold); }
    .run .b { stroke-width: 2; opacity: .5; }
    .run .l { stroke-width: 3; stroke-linecap: round; stroke-dasharray: 14 86; animation: run 2.4s linear infinite; }
    @keyframes run { to { stroke-dashoffset: -100; } }
    .tag { position: fixed; background: var(--bg); color: var(--text); font-size: 12.5px; font-weight: 500;
      padding: 4px 9px; border-radius: 7px; box-shadow: 0 1px 2px rgb(0 0 0 / .2); white-space: nowrap;
      max-width: 40ch; overflow: hidden; text-overflow: ellipsis; }
    .pa { position: fixed; pointer-events: auto; width: max-content; }
    .pill { display: flex; flex-wrap: wrap; justify-content: center; align-items: center; gap: 4px; background: var(--bg);
      border-radius: 12px; padding: 5px; box-shadow: var(--shadow); white-space: nowrap; max-width: calc(100vw - 32px); }
    @media (max-width: 480px) {
      .pill .label { display: none; }
      .pill { gap: 2px; }
      .seg button { padding: 5px 6px; min-width: 24px; }
      .pill .ib { padding: 6px 7px; }
      .pill .ib.keep { padding: 6px 12px; }
      .sep { margin: 5px 1px; }
    }
    .txt { padding: 0 10px; }
    .pill .gold { display: inline-flex; padding-left: 8px; color: var(--gold); }
    .ask { width: min(700px, calc(100vw - 32px)); background: var(--bg); border-radius: 14px; padding: 8px; box-shadow: var(--shadow); }
    .row { display: flex; gap: 6px; align-items: center; }
    .line { padding: 4px 4px 8px; color: var(--text); }
    .acts { display: flex; flex-wrap: wrap; justify-content: space-between; gap: 2px; padding: 6px 0 0; }
    .acts .ib { color: oklch(86% 0 0); }
    .inp { flex: 1; min-width: 0; background: var(--well); border: 1px solid var(--line); border-radius: 8px; color: var(--text);
      font: inherit; font-size: 14px; padding: 9px 12px; outline: none; caret-color: var(--gold); }
    .inp::placeholder { color: var(--muted); }
    .inp:focus { border-color: var(--gold); }
    .ib { appearance: none; border: 0; background: transparent; color: var(--text); font: inherit; padding: 6px 10px;
      border-radius: 7px; cursor: pointer; display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; line-height: 1.3; }
    .ib:hover { background: var(--raised); }
    .ib:focus-visible, .seg button:focus-visible { outline: 2px solid var(--gold); outline-offset: 1px; }
    .ib.q { color: var(--muted); }
    .ib.q:hover { color: var(--text); }
    .ib.keep { background: var(--gold); color: var(--on-gold); font-weight: 600; padding: 6px 14px; }
    .ib.keep:hover { background: oklch(89% .16 84); }
    .ib.keep[disabled] { opacity: .4; cursor: default; }
    .row .keep { padding: 8px 10px; }
    .ib[aria-pressed="true"] { background: var(--raised); }
    .seg { display: inline-flex; background: var(--well); border-radius: 8px; padding: 2px; gap: 2px; box-shadow: inset 0 1px 2px rgb(0 0 0 / .5); }
    .seg button { appearance: none; border: 0; background: transparent; color: var(--muted); font: inherit; padding: 5px 10px;
      min-width: 30px; border-radius: 6px; cursor: pointer; position: relative; font-variant-numeric: tabular-nums; }
    .seg button:hover { color: var(--text); }
    .seg button[aria-pressed="true"] { background: var(--raised); color: var(--text);
      box-shadow: inset 0 1px 0 rgb(255 255 255 / .07), 0 1px 2px rgb(0 0 0 / .45); }
    .seg button[aria-pressed="true"]::after { content: ""; position: absolute; left: 50%; width: 12px; margin-left: -6px; bottom: 2px;
      height: 2px; border-radius: 2px; background: var(--gold); }
    .seg button.in { animation: arrive .5s cubic-bezier(.16, 1, .3, 1); }
    @keyframes arrive { from { opacity: 0; transform: translateX(-6px); } }
    .sep { width: 1px; align-self: stretch; background: var(--line); margin: 5px 4px; flex: none; }
    .was { position: fixed; background-repeat: no-repeat; }
    .cmp-h { position: fixed; width: 0; cursor: ew-resize; pointer-events: auto; touch-action: none; }
    .cmp-h::before { content: ""; position: absolute; top: 0; bottom: 0; left: -1px; width: 2px; background: var(--bg);
      box-shadow: 0 0 0 1px rgb(255 255 255 / .75); }
    .cmp-h::after { content: ""; position: absolute; top: 0; bottom: 0; left: -14px; width: 28px; }
    .grip { position: absolute; top: 50%; left: 0; transform: translate(-50%, -50%); width: 38px; height: 38px; border-radius: 50%;
      background: var(--bg); color: var(--text); display: grid; place-items: center; box-shadow: var(--shadow); z-index: 1; }
    .grip svg { width: 18px; height: 18px; }
    .cmp-l { position: fixed; background: var(--bg); color: var(--text); font-size: 12px; font-weight: 500; padding: 5px 9px; border-radius: 6px; }
    @media (prefers-reduced-motion: reduce) {
      .run .l { animation: none; stroke-dasharray: none; opacity: .85; }
      .seg button.in { animation: none; }
      * { transition: none !important; }
    }`;

  let host = null, $ = null, port = null, loop = 0;
  /**
   * mode: picking (hover outlines, a click picks), asking (the field and the actions), working (the light travels),
   * ready (the versions), and kept (the line after Keep, while the next pick may start).
   */
  const S = { mode: 'off', hover: null, el: null, pick: null, counts: null, action: null, versions: [], cur: 0, cmp: false,
    cx: 0.5, streaming: false, pending: 0, line: '', snap: null, fresh: 0, draw: 0 };

  const esc = (text) => String(text).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
  const ours = (e) => e.target === host;
  const labelOf = (el) => {
    const aria = el.getAttribute('aria-label');
    if (aria) return aria.slice(0, 60);
    const cls = [...el.classList][0];
    if (cls) { const s = cls.replace(/[-_]+/g, ' ').trim(); return s[0].toUpperCase() + s.slice(1); }
    return el.localName;
  };
  const pickable = (el) => el instanceof Element && el !== host && el !== document.documentElement && el !== document.body;
  /** What the person sees now: the variant on view, else the element itself. */
  const shownRoot = () => document.querySelector('[data-live-variant] > .v-root') ?? S.el;

  /* --------------------------------- the port --------------------------------- */

  function send(message) {
    if (!port) {
      port = (L.connect ?? (() => chrome.runtime.connect({ name: 'live' })))();
      port.onMessage.addListener(heard);
      port.onDisconnect.addListener(() => {
        port = null;
        if (S.mode === 'working' || S.streaming) { S.streaming = false; S.pending = 0; fail('failed'); }
      });
    }
    port.postMessage(message);
  }

  let snapped = null;
  function heard(message) {
    if ('snap' in message) { snapped?.(message.snap); return; }
    // Events of a draw since stopped or replaced are not this one's.
    if (message.draw !== S.draw) return;
    if (message.redraw !== undefined) {
      // A redraw ends once, at its terminal event, whether a variant came before it or not.
      if (message.variant) check(message.variant, true);
      else if (message.failed || message.done) { S.pending = Math.max(0, S.pending - 1); settle(); }
      return;
    }
    if (message.variant) check(message.variant, false);
    else if (message.failed) { S.streaming = false; if (S.versions.length) settle(); else fail(message.failed); }
    else if (message.done) { S.streaming = false; settle(); }
  }

  /* ------------------------------ drawing and checks ------------------------------ */

  /** Shows the version on view again, or the element itself: after a check drew another one out of sight. */
  function showCurrent() {
    const v = S.versions[S.cur - 1];
    if (v) L.render.show(S.el, v, `live-${v.index}`, S.pick.urls);
    else L.render.restore();
  }

  /** Draws a variant, counts its boxes against the original's and shows what was on view again, all in one task: nothing paints between. */
  function check(raw, redrawn) {
    if (S.mode !== 'working' && S.mode !== 'ready') return;
    const v = { index: raw.index, css: raw.css ?? '', html: raw.edits ? L.edits.apply(S.pick.html, raw.edits).html : raw.html, raw };
    let reasons = [];
    try {
      const wrapper = L.render.show(S.el, v, `live-${v.index}`, S.pick.urls);
      reasons = L.checks.verdict(S.action, S.counts, L.checks.count(wrapper));
    } catch {
      reasons = null;
    }
    showCurrent();
    if (reasons?.length === 0) {
      S.versions.push(v);
      S.fresh = S.versions.length;
      if (S.mode === 'working') { S.mode = 'ready'; S.cur = 1; showCurrent(); }
    } else if (reasons && !redrawn) {
      S.pending++;
      const words = [...new Set(reasons.map((r) => REASONS.find(([re]) => re.test(r))?.[1]).filter(Boolean))];
      send({ redraw: { id: S.draw, variant: v.index, reasons: words, previous: raw.edits ? { edits: raw.edits, css: raw.css } : { html: raw.html, css: raw.css } } });
    }
    settle();
  }

  /** Every draw and redraw over: none that passed is a failed draw; otherwise the light stops. */
  function settle() {
    if (!S.streaming && !S.pending && !S.versions.length && S.mode === 'working') { fail('failed'); return; }
    draw();
  }

  function fail(why) {
    if (port) send({ stop: true });
    S.draw++; S.streaming = false; S.pending = 0;
    L.render.restore();
    S.versions = []; S.cur = 0; S.cmp = false;
    S.line = lineFor(why);
    set('asking');
  }

  /** The element's pixels before any variant shows, for Compare: from the tab's capture, cropped to the element. */
  async function takeSnap() {
    const el = S.el;
    const r = el.getBoundingClientRect();
    const pill = $.pa.getBoundingClientRect();
    const covers = pill.bottom > r.top && pill.top < r.bottom && pill.right > r.left && pill.left < r.right;
    if (covers) host.style.setProperty('visibility', 'hidden', 'important');
    $.tag.style.visibility = 'hidden';
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    const url = await new Promise((done) => { snapped = done; send({ snap: true }); setTimeout(() => done(null), 1500); });
    snapped = null;
    host.style.removeProperty('visibility');
    $.tag.style.visibility = '';
    if (!url || S.el !== el) return null;
    const vis = { left: Math.max(0, r.left), top: Math.max(0, r.top), right: Math.min(innerWidth, r.right), bottom: Math.min(innerHeight, r.bottom) };
    if (vis.right <= vis.left || vis.bottom <= vis.top) return null;
    return { url, vw: innerWidth, vh: innerHeight, dx: vis.left - r.left, dy: vis.top - r.top, x: vis.left, y: vis.top, w: vis.right - vis.left, h: vis.bottom - vis.top };
  }

  async function go(action) {
    const ask = $.pa.querySelector('.inp')?.value.trim() ?? '';
    if (!action && !ask) return;
    S.action = action; S.ask = ask; S.line = ''; S.versions = []; S.cur = 0; S.cmp = false; S.pending = 0;
    S.streaming = true;
    set('working');
    const draw = ++S.draw;
    S.snap = await takeSnap();
    if (S.draw !== draw || S.mode !== 'working') return;
    const { label, url, html, css } = S.pick;
    send({ draw: { id: draw, action, ask, pick: { label, url, html, css } } });
  }

  function stop() {
    send({ stop: true });
    S.draw++; S.streaming = false; S.pending = 0;
    L.render.restore();
    S.versions = []; S.cur = 0; S.cmp = false;
  }

  /* ------------------------------ the person's moves ------------------------------ */

  function pick(el) {
    if (S.mode === 'working' || S.mode === 'ready') stop();
    S.el = el;
    S.pick = L.capture.capture(el);
    S.counts = L.checks.count(el);
    S.hover = null; S.line = ''; S.snap = null;
    set('asking');
    $.pa.querySelector('.inp')?.focus({ preventScroll: true });
  }

  function flip(by) {
    const n = S.versions.length + 1;
    S.cur = (S.cur + by + n) % n;
    S.line = '';
    if (!S.cur) S.cmp = false;
    S.fresh = 0;
    showCurrent();
    draw();
  }

  /** What the person's coding agent needs to make the kept version real in the source. */
  function instruction(v) {
    const { selector, label } = S.pick;
    const { html, css, edits } = v.raw;
    return [
      `Page: ${location.pathname}`,
      `Element: ${selector} (${label})`,
      ...(S.action ? [`Action: ${S.action}`] : []),
      ...(S.ask ? [`Ask: ${S.ask}`] : []),
      '',
      ...(edits ? ['Edits:', JSON.stringify(edits, null, 2)] : ['HTML:', html]),
      ...(css ? ['', 'CSS:', css] : []),
      '',
      'Apply this design to the source of this element.',
    ].join('\n');
  }

  /**
   * Copies `text` through the async clipboard, started at once inside the press. It fires no copy event the page could
   * use to swap the text. A page over plain http off this machine (a LAN address, a `.local` name) has none: `insecure`.
   * Resolves to `copied`, `insecure` or `failed`.
   */
  function copy(text) {
    if (typeof navigator.clipboard?.writeText !== 'function') return Promise.resolve('insecure');
    return navigator.clipboard.writeText(text).then(() => 'copied', () => 'failed');
  }

  // TODO(REN-2536): hand the kept version to the person's own coding agent over native messaging (walks/agent.js's
  // relay to the CLI) once the CLI side exists. Until then it is copied for them to paste. It never goes to our server.
  async function keep() {
    const v = S.versions[S.cur - 1];
    if (!v) return;
    // Nothing more is drawn once one is kept: the server stops paying for the rest.
    send({ stop: true });
    S.draw++; S.streaming = false; S.pending = 0; S.line = ''; S.cmp = false;
    // Written while the press still counts as the person's: the clipboard takes nothing later.
    const copied = copy(instruction(v));
    L.render.restore();
    const how = await copied;
    if (how === 'copied') { S.versions = []; S.cur = 0; set('kept'); return; }
    // Not copied: the versions are still there to keep.
    S.line = how === 'insecure' ? LINES.insecure : LINES.copy;
    showCurrent();
    set('ready');
  }

  function discard() {
    stop();
    set('asking');
  }

  /** Esc: one step back each time, then Live closes. */
  function back() {
    if (S.mode === 'working' || S.mode === 'ready') discard();
    else if (S.mode === 'asking') { S.el = null; S.pick = null; S.line = ''; set('picking'); }
    else close();
  }

  /* ------------------------------ page listeners ------------------------------ */

  const picking = () => S.mode === 'picking' || S.mode === 'kept';
  // Only the person's own input acts: an event the page made up (`isTrusted` false) is never Live's.
  function onMove(e) {
    if (!e.isTrusted || !picking()) return;
    const el = ours(e) ? null : e.target;
    if (el !== S.hover) { S.hover = pickable(el) ? el : null; draw(); }
  }
  // While picking, the page never hears the press that picks: no link opens, no button runs.
  function onPress(e) {
    if (!e.isTrusted || !picking() || ours(e) || !pickable(e.target)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.type === 'click') pick(e.target);
  }
  function onKey(e) {
    if (!e.isTrusted || S.mode === 'off') return;
    // The root is closed, so the page's event path stops at the host: what has focus inside it says where the key went.
    const inner = e.target === host ? $.root.activeElement : e.target;
    const field = inner instanceof Element && inner.matches('input, textarea, select, [contenteditable=""], [contenteditable="true"]');
    let handled = true;
    if (e.key === 'Escape') back();
    else if (S.mode === 'ready' && !field) {
      if (e.key === 'ArrowRight') flip(1);
      else if (e.key === 'ArrowLeft') flip(-1);
      else if (e.key === 'c' || e.key === 'C') { if (!e.metaKey && !e.ctrlKey && S.snap) toggleCompare(); else handled = false; }
      // Enter on a focused button presses that button instead.
      else if (e.key === 'Enter' && !(inner instanceof Element && inner.closest('button'))) keep();
      else handled = false;
    } else handled = false;
    if (handled) { e.preventDefault(); e.stopImmediatePropagation(); }
  }
  const PRESSES = ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'auxclick', 'dblclick'];

  /* ---------------------------------- drawing ---------------------------------- */

  function toggleCompare() {
    S.cmp = !S.cmp;
    if (S.cmp && !S.cur) { S.cur = 1; showCurrent(); }
    draw();
  }

  function set(mode) {
    S.mode = mode;
    if (mode !== 'ready') S.cmp = false;
    draw();
  }

  /** The pill's content for the mode; positions are `place`'s. */
  function draw() {
    if (!host) return;
    const { pa } = $;
    const busy = S.streaming || S.pending > 0;
    let h = '';
    if (S.mode === 'asking') {
      h = `<form class="ask">${S.line ? `<div class="line" role="status">${esc(S.line)}</div>` : ''}<div class="row">
        <input class="inp" placeholder="Describe a change" aria-label="Describe a change" autocomplete="off" value="${esc(S.ask ?? '')}">
        <button class="ib keep" aria-label="Go">${ICON.send}</button></div>
        <div class="acts">${ACTIONS.map((a) => `<button type="button" class="ib" data-go="${a}">${a[0].toUpperCase()}${a.slice(1)}</button>`).join('')}</div></form>`;
    } else if (S.mode === 'working') {
      h = `<div class="pill"><span class="txt" role="status">${S.action ? `Making it ${esc(S.action)}` : 'Making your change'}</span><span class="sep"></span><button class="ib q" data-a="stop">Stop</button></div>`;
    } else if (S.mode === 'ready') {
      const seg = ['Original', ...S.versions.map((_, i) => String(i + 1))].map((label, i) => `<button type="button" data-v="${i}" aria-pressed="${S.cur === i}"
        class="${i && i === S.fresh ? 'in' : ''}" aria-label="${i ? `Version ${i}` : 'Original'}">${label}</button>`).join('');
      h = `<div class="pill" aria-busy="${busy}">${S.line ? `<span class="txt" role="status">${esc(S.line)}</span><span class="sep"></span>` : ''}<div class="seg" role="group" aria-label="Versions">${seg}</div><span class="sep"></span>
        ${S.snap ? `<button type="button" class="ib" data-a="cmp" aria-pressed="${S.cmp}" aria-label="Compare">${ICON.cmp}<span class="label">Compare</span></button><span class="sep"></span>` : ''}
        <button type="button" class="ib q" data-a="discard">Discard</button><button type="button" class="ib keep" data-a="keep" ${S.cur ? '' : 'disabled'}>Keep</button></div>`;
    } else if (S.mode === 'kept') {
      h = `<div class="pill" role="status"><span class="gold">${ICON.check}</span><span class="txt">Copied for your coding agent</span></div>`;
    }
    // Only a new mode or new versions redraw the pill: typing and focus stay where they are.
    const key = `${S.mode}|${S.line}|${S.versions.length}|${S.cur}|${S.cmp}|${busy}|${S.action}|${Boolean(S.snap)}`;
    if (pa.dataset.key !== key) {
      const focused = $.root.activeElement?.dataset?.v ?? $.root.activeElement?.dataset?.a;
      pa.dataset.key = key;
      pa.innerHTML = h;
      pa.hidden = !h;
      if (focused) pa.querySelector(`[data-v="${focused}"], [data-a="${focused}"]`)?.focus({ preventScroll: true });
      S.fresh = 0;
    }
    $.run.toggleAttribute('hidden', !(busy && (S.mode === 'working' || S.mode === 'ready')));
    $.cmpL.textContent = `Version ${S.cur}`;
    place();
  }

  const px = (n) => `${Math.round(n)}px`;
  function box(node, left, top, width, height) {
    node.style.left = px(left); node.style.top = px(top);
    if (width !== undefined) { node.style.width = px(width); node.style.height = px(height); }
  }

  /** Puts the outline, the light, the tag, the pill and Compare where the element is now; every frame while Live is open. */
  function place() {
    if (!host) return;
    const { ring, run, tag, pa, was, cmpH, cmpO, cmpL } = $;
    if (S.el && !S.el.isConnected && !document.querySelector('[data-live-variant]')) { S.el = null; set('picking'); }
    const anchor = picking() ? S.hover : shownRoot();
    const pinned = S.mode === 'kept' ? S.el : anchor;
    const r = anchor?.getBoundingClientRect();
    // The light travels the outline while drawing; the outline itself steps aside for it and for Compare.
    ring.hidden = !r || S.cmp || !run.hasAttribute('hidden');
    ring.classList.toggle('hover', picking());
    tag.hidden = !r || S.cmp;
    if (r) {
      box(ring, r.left - 6, r.top - 6, r.width + 12, r.height + 12);
      tag.textContent = picking() ? labelOf(anchor) : S.pick?.label ?? '';
      // Inside the outline's top-left corner, so it covers only the element it names.
      box(tag, Math.max(r.left, 8), Math.min(Math.max(r.top, 8), r.bottom - tag.offsetHeight));
      const w = r.width + 12, h = r.height + 12;
      box(run, r.left - 6, r.top - 6, w, h);
      run.setAttribute('width', w); run.setAttribute('height', h);
      for (const rect of run.querySelectorAll('rect')) {
        rect.setAttribute('x', 1.5); rect.setAttribute('y', 1.5); rect.setAttribute('width', Math.max(0, w - 3)); rect.setAttribute('height', Math.max(0, h - 3));
      }
    }
    const p = pinned?.getBoundingClientRect();
    if (p && !pa.hidden) {
      const pw = pa.offsetWidth, ph = pa.offsetHeight;
      box(pa, Math.max(16, Math.min(innerWidth - pw - 16, p.left + p.width / 2 - pw / 2)), Math.max(16, Math.min(innerHeight - ph - 16, p.bottom + 16)));
    }
    // Compare: the original's pixels over the version, clipped at the handle, which stops above the pill.
    const comparing = S.cmp && S.cur > 0 && S.snap && r;
    was.hidden = cmpH.hidden = cmpO.hidden = cmpL.hidden = !comparing;
    if (comparing) {
      const s = S.snap;
      const x = r.left + S.cx * r.width;
      box(was, r.left + s.dx, r.top + s.dy, s.w, s.h);
      was.style.backgroundImage = `url("${s.url}")`;
      was.style.backgroundSize = `${s.vw}px ${s.vh}px`;
      was.style.backgroundPosition = `${-s.x}px ${-s.y}px`;
      was.style.clipPath = `inset(0 ${Math.max(0, r.left + s.dx + s.w - x)}px 0 0)`;
      const pillTop = pa.hidden ? Infinity : pa.getBoundingClientRect().top;
      const bottom = Math.min(r.bottom, innerHeight, pillTop - 8);
      const top = Math.max(r.top, 0);
      box(cmpH, x, top, 0, Math.max(0, bottom - top));
      box(cmpO, r.left + 12, Math.max(r.top, 0) + 12);
      box(cmpL, r.right - 12 - cmpL.offsetWidth, Math.max(r.top, 0) + 12);
    }
  }

  function tick() {
    place();
    loop = requestAnimationFrame(tick);
  }

  /* ------------------------------- mount and close ------------------------------- */

  function mount() {
    host = document.createElement('div');
    host.className = 'impeccable-live';
    // Closed: the page can't read the pill, or the picture Compare holds of it.
    const root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>${CSS}</style><div class="ui">
      <div class="was" hidden></div>
      <div class="ring" hidden></div>
      <svg class="run" hidden aria-hidden="true"><rect class="b" rx="12"/><rect class="l" rx="12" pathLength="100"/></svg>
      <div class="cmp-h" hidden><span class="grip">${ICON.grip}</span></div>
      <span class="cmp-l o" hidden>Original</span><span class="cmp-l v" hidden></span>
      <div class="tag" hidden></div>
      <div class="pa" hidden></div></div>`;
    const q = (s) => root.querySelector(s);
    $ = { root, ring: q('.ring'), run: q('.run'), tag: q('.tag'), pa: q('.pa'), was: q('.was'), cmpH: q('.cmp-h'), cmpO: q('.cmp-l.o'), cmpL: q('.cmp-l.v') };
    $.pa.addEventListener('click', (e) => {
      if (!e.isTrusted) return;
      const t = e.target.closest('button');
      if (!t) return;
      if (t.dataset.go) { e.preventDefault(); void go(t.dataset.go); }
      else if (t.dataset.v) { S.cur = Number(t.dataset.v); if (!S.cur) S.cmp = false; S.fresh = 0; showCurrent(); draw(); }
      else if (t.dataset.a === 'stop') discard();
      else if (t.dataset.a === 'discard') discard();
      else if (t.dataset.a === 'keep') keep();
      else if (t.dataset.a === 'cmp') toggleCompare();
    });
    $.pa.addEventListener('submit', (e) => { e.preventDefault(); if (e.isTrusted) void go(null); });
    $.pa.addEventListener('input', (e) => { if (e.target.matches('.inp')) S.ask = e.target.value; });
    $.cmpH.addEventListener('pointerdown', (e) => {
      if (!e.isTrusted) return;
      $.cmpH.setPointerCapture(e.pointerId);
      const move = (ev) => { const r = shownRoot().getBoundingClientRect(); S.cx = Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)); place(); };
      $.cmpH.addEventListener('pointermove', move);
      $.cmpH.addEventListener('pointerup', () => $.cmpH.removeEventListener('pointermove', move), { once: true });
    });
    // The page hears none of the pill's typing or presses.
    for (const type of ['keydown', 'keyup', 'keypress', 'input', 'beforeinput', ...PRESSES]) host.addEventListener(type, (e) => e.stopPropagation());
    document.documentElement.append(host);
    addEventListener('pointermove', onMove, true);
    for (const type of PRESSES) addEventListener(type, onPress, true);
    addEventListener('keydown', onKey, true);
    loop = requestAnimationFrame(tick);
  }

  function close() {
    if (S.streaming || S.pending) send({ stop: true });
    L.render.restore();
    cancelAnimationFrame(loop);
    removeEventListener('pointermove', onMove, true);
    for (const type of PRESSES) removeEventListener(type, onPress, true);
    removeEventListener('keydown', onKey, true);
    host?.remove();
    host = null;
    port?.disconnect();
    port = null;
    Object.assign(S, { mode: 'off', hover: null, el: null, pick: null, versions: [], cur: 0, cmp: false, streaming: false, pending: 0, line: '', snap: null, draw: S.draw + 1 });
  }

  function start() {
    if (!host) mount();
    if (S.mode === 'off') set('picking');
  }

  /** `root()`: the pill's shadow root, for this world's own tests; the page never sees this object. */
  L.pill = { start, close, root: () => $?.root ?? null };
  start();
})();
