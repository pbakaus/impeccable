// Live (REN-2536, REN-2866): the picker and the bar. The skill's Live bar (skill/scripts/live-browser.js) gave the
// controls people know: the outline, a bar under the element, arrows to step through variants, a way out. The pill gave
// the simplifications: one field with the actions as plain keys under it, plain working words with Stop, Compare, Keep.
// The look is the app's and Loop's (pristine brand.css and design-system/DESIGN.md: paper, ink, one gold key, mono
// legends), light or dark as the person's system is, as Loop follows it.
// The person points at an element of their own page and clicks it; the bar under it asks what to change, says it is
// working while a light travels the element's outline, steps through the variants that pass the check, and copies the
// one kept for their coding agent. Everything Live draws sits in one fixed root (`.impeccable-live`, its own shadow
// tree), so nothing on the page moves, and the page's own measurements leave it out (content-script.js `OWN`).
// A classic script for the content world, loaded after sanitize, edits, capture, render and checks; adds `pill`.
(() => {
  const L = globalThis.ImpeccableLive;
  if (L.pill) { L.pill.start(); return; }

  /** The actions Live draws, in the skill bar's order (crates/live/src/vocabulary.rs). */
  const ACTIONS = [['bolder', 'Bolder'], ['quieter', 'Quieter'], ['distill', 'Distill'], ['polish', 'Polish'], ['typeset', 'Typeset'],
    ['colorize', 'Colorize'], ['layout', 'Layout'], ['delight', 'Delight'], ['overdrive', 'Overdrive']];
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
  // Small stroked inline icons on a 24 grid (DESIGN.md, Shapes), drawn at 16px.
  const svg = (body) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
  const ICON = {
    go: svg('<path d="M5 12h14"/><path d="m13 6 6 6-6 6"/>'),
    check: svg('<path d="M5 12.5l4.5 4.5L19 7.5"/>'),
    x: svg('<path d="M7 7l10 10M17 7 7 17"/>'),
    prev: svg('<path d="m14.5 6-6 6 6 6"/>'),
    next: svg('<path d="m9.5 6 6 6-6 6"/>'),
    cmp: svg('<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M12 3v18"/>'),
    grip: svg('<path d="m9 8-4 4 4 4M15 8l4 4-4 4"/>'),
  };

  // Tokens from pristine brand.css (light :81, dark :822 and :995), roles from design-system/DESIGN.md. The page can't
  // load the brand faces into this root, so Albert Sans and JetBrains Mono fall to their own stated stacks.
  const LIGHT = `--paper: oklch(97.8% 0 0); --float: oklch(100% 0 0); --field: oklch(100% 0 0); --inset: oklch(95% 0 0);
      --text: oklch(20% 0 0); --text-2: oklch(39% 0 0); --muted: oklch(48% 0 0); --rule: oklch(90% 0 0); --edge: oklch(82% 0 0);
      --control: oklch(56% 0 0); --hover: oklch(94% 0 0); --current: oklch(89% 0 0); --action: oklch(20% 0 0);
      --action-hover: oklch(30% 0 0); --on-action: oklch(100% 0 0); --focus: oklch(57% 0 0); --pick: oklch(85% .055 188);
      --pick-text: oklch(23% .025 188); --shade: oklch(13% 0 0 / .14); --cap-light: oklch(100% 0 0 / .85);`;
  const DARK = `--paper: oklch(17% 0 0); --float: oklch(32% 0 0); --field: oklch(20% 0 0); --inset: oklch(13% 0 0);
      --text: oklch(95% 0 0); --text-2: oklch(82% 0 0); --muted: oklch(73% 0 0); --rule: oklch(30% 0 0); --edge: oklch(38% 0 0);
      --control: oklch(66% 0 0); --hover: oklch(30% 0 0); --current: oklch(30% 0 0); --action: oklch(95% 0 0);
      --action-hover: oklch(88% 0 0); --on-action: oklch(13% 0 0); --focus: oklch(64% 0 0); --pick: oklch(38% .055 188);
      --pick-text: oklch(97% .01 188); --shade: oklch(0% 0 0 / .48); --cap-light: oklch(100% 0 0 / .12);`;
  const CSS = `
    :host { all: initial !important; position: fixed !important; inset: 0 !important; z-index: 2147483647 !important;
      pointer-events: none !important; contain: strict !important; display: block !important; }
    * { box-sizing: border-box; }
    .ui { ${LIGHT}
      --gold: oklch(84% .19 80.46); --on-gold: oklch(13% 0 0);
      --overlay: 0 3px 8px var(--shade), 0 18px 48px var(--shade); --raised: 0 1px 3px var(--shade), 0 5px 12px var(--shade);
      --cap: inset 0 1px 0 var(--cap-light), 0 1px 2px var(--shade);
      --sans: "Albert Sans", "Avenir Next", "Helvetica Neue", Arial, sans-serif;
      --mono: "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
      font: 400 13px/20px var(--sans); color: var(--text); -webkit-font-smoothing: antialiased; }
    @media (prefers-color-scheme: dark) { .ui { ${DARK} } }
    .ui ::selection { background: var(--pick); color: var(--pick-text); }
    svg { width: 16px; height: 16px; flex: none; display: block; }
    [hidden] { display: none !important; }
    /* A picked picture is an ink ring with a paper halo, so it shows on any page. */
    .ring { position: fixed; border: 2px solid var(--text); border-radius: 4px; box-shadow: 0 0 0 1px var(--paper), inset 0 0 0 1px var(--paper); }
    .run { position: fixed; overflow: visible; }
    .run rect { fill: none; }
    .run .b { stroke: var(--paper); stroke-width: 4; opacity: .7; }
    .run .l { stroke: var(--text); stroke-width: 2; stroke-linecap: round; stroke-dasharray: 18 82; animation: run 2.4s linear infinite; }
    @keyframes run { to { stroke-dashoffset: -100; } }
    /* Legends: mono caps printed on a small float. */
    .tag, .cmp-l { position: fixed; height: 20px; padding: 0 6px; border-radius: 2px; background: var(--float); color: var(--text);
      box-shadow: var(--raised); font: 500 11px/20px var(--mono); letter-spacing: .08em; text-transform: uppercase; white-space: nowrap;
      max-width: 40ch; overflow: hidden; text-overflow: ellipsis; }
    .pa { position: fixed; pointer-events: auto; width: max-content; max-width: calc(100vw - 16px); }
    .bar { display: flex; align-items: center; gap: 4px; padding: 4px; background: var(--float); border: 1px solid var(--rule);
      border-radius: 8px; box-shadow: var(--overlay); white-space: nowrap; }
    .bar.ask { display: block; width: min(600px, calc(100vw - 16px)); padding: 8px; }
    .row { display: flex; gap: 8px; align-items: center; }
    .line { padding: 0 4px 8px; color: var(--text); white-space: normal; }
    .inp { flex: 1; min-width: 0; height: 32px; padding: 0 11px; margin: 0; background: var(--field); color: var(--text);
      border: 1px solid var(--control); border-radius: 4px; box-shadow: inset 0 1px 2px var(--shade); font: inherit; font-size: 14px;
      outline: none; caret-color: var(--text); }
    .inp::placeholder { color: var(--muted); opacity: 1; }
    .inp:focus { border-color: var(--text); }
    .acts { display: flex; flex-wrap: wrap; gap: 2px; padding-top: 8px; }
    .k { appearance: none; border: 0; background: transparent; color: var(--text-2); font: 500 13px/20px var(--sans); height: 32px;
      padding: 0 8px; border-radius: 4px; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; gap: 6px; }
    .k:hover { background: var(--hover); color: var(--text); }
    .k:focus-visible { outline: 1.5px solid var(--focus); outline-offset: 2px; }
    .k.i { width: 32px; padding: 0; }
    .k[aria-pressed="true"] { background: var(--current); color: var(--text); }
    .k.ink { background: var(--action); color: var(--on-action); box-shadow: var(--cap); padding: 0 12px; }
    .k.ink.i { padding: 0; }
    .k.ink:hover { background: var(--action-hover); color: var(--on-action); }
    /* The one gold key: the action we want taken here. Gold never wears an outline. */
    .k.gold { background: var(--gold); color: var(--on-gold); padding: 0 12px 0 10px; }
    .k.gold:hover { background: var(--gold); color: var(--on-gold); filter: brightness(1.05); }
    .k.gold[disabled] { background: var(--inset); color: var(--muted); cursor: default; filter: none; }
    .txt { padding: 0 8px; color: var(--text); }
    .count { min-width: 56px; text-align: center; font: 500 11px/16px var(--mono); letter-spacing: .02em; color: var(--text-2);
      font-variant-numeric: tabular-nums; text-transform: uppercase; }
    .sep { width: 1px; align-self: stretch; background: var(--rule); margin: 4px 4px; flex: none; }
    .bar .mark { display: inline-flex; padding-left: 6px; color: var(--text); }
    .was { position: fixed; background-repeat: no-repeat; }
    .cmp-h { position: fixed; width: 0; cursor: ew-resize; pointer-events: auto; touch-action: none; }
    .cmp-h::before { content: ""; position: absolute; top: 0; bottom: 0; left: -1px; width: 2px; background: var(--text);
      box-shadow: 0 0 0 1px var(--paper); }
    .cmp-h::after { content: ""; position: absolute; top: 0; bottom: 0; left: -14px; width: 28px; }
    .grip { position: absolute; top: 50%; left: 0; transform: translate(-50%, -50%); width: 32px; height: 32px; border-radius: 50%;
      background: var(--float); color: var(--text); display: grid; place-items: center; box-shadow: var(--overlay); z-index: 1; }
    @media (max-width: 480px) { .bar .label { display: none; } }
    @media (pointer: coarse) { .k, .k.i, .inp { min-width: 44px; height: 44px; } }
    @media (prefers-reduced-motion: reduce) { .run .l { animation: none; stroke-dasharray: none; opacity: .85; } }`;

  let host = null, $ = null, port = null, loop = 0;
  /**
   * mode: picking (hover outlines, a click picks), asking (the field and the actions), working (the light travels), ready
   * (the versions), and kept (the line after Keep, while the next pick may start).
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
    $.tag.style.visibility = $.run.style.visibility = 'hidden';
    await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    const url = await new Promise((done) => { snapped = done; send({ snap: true }); setTimeout(() => done(null), 1500); });
    snapped = null;
    host.style.removeProperty('visibility');
    $.tag.style.visibility = $.run.style.visibility = '';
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
      // One way to choose: every action is a plain key under the field, and a press draws at once with what is typed.
      h = `<form class="bar ask">${S.line ? `<div class="line" role="status">${esc(S.line)}</div>` : ''}<div class="row">
        <input class="inp" placeholder="Describe a change" aria-label="Describe a change" autocomplete="off" value="${esc(S.ask ?? '')}">
        <button class="k ink i" data-a="go" aria-label="Go">${ICON.go}</button></div>
        <div class="acts" role="group" aria-label="Actions">${ACTIONS.map(([a, label]) => `<button type="button" class="k" data-go="${esc(a)}">${esc(label)}</button>`).join('')}</div></form>`;
    } else if (S.mode === 'working') {
      h = `<div class="bar"><span class="txt" role="status">${esc(S.action ? `Making it ${S.action}` : 'Making your change')}</span><span class="sep"></span><button type="button" class="k" data-a="stop">Stop</button></div>`;
    } else if (S.mode === 'ready') {
      // The skill bar's stepper, with the element itself one step before the first version.
      const n = S.versions.length;
      h = `<div class="bar" aria-busy="${busy}">${S.line ? `<span class="txt" role="status">${esc(S.line)}</span><span class="sep"></span>` : ''}
        <button type="button" class="k i" data-a="prev" aria-label="Previous">${ICON.prev}</button>
        <span class="count" role="status" aria-label="Versions">${esc(S.cur ? `${S.cur}/${n}` : 'Original')}</span>
        <button type="button" class="k i" data-a="next" aria-label="Next">${ICON.next}</button>
        ${S.snap ? `<span class="sep"></span><button type="button" class="k" data-a="cmp" aria-pressed="${S.cmp}" aria-label="Compare">${ICON.cmp}<span class="label">Compare</span></button>` : ''}
        <span class="sep"></span><button type="button" class="k gold" data-a="keep" ${S.cur ? '' : 'disabled'}>${ICON.check}Keep</button>
        <button type="button" class="k i" data-a="discard" aria-label="Discard">${ICON.x}</button></div>`;
    } else if (S.mode === 'kept') {
      h = `<div class="bar" role="status"><span class="mark">${ICON.check}</span><span class="txt">Copied for your coding agent</span></div>`;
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
    tag.hidden = !r || S.cmp;
    if (r) {
      // The skill bar's outline: 2px of gold just outside the element.
      const w = r.width + 4, h = r.height + 4;
      box(ring, r.left - 2, r.top - 2, w, h);
      tag.textContent = picking() ? labelOf(anchor) : S.pick?.label ?? '';
      box(run, r.left - 2, r.top - 2, w, h);
      run.setAttribute('width', w); run.setAttribute('height', h);
      for (const rect of run.querySelectorAll('rect')) {
        rect.setAttribute('x', 1); rect.setAttribute('y', 1); rect.setAttribute('width', Math.max(0, w - 2)); rect.setAttribute('height', Math.max(0, h - 2));
      }
    }
    const p = pinned?.getBoundingClientRect();
    if (p && !pa.hidden) {
      // As the skill's bar: 8px under the element, else 8px over it, else held at the bottom of the window.
      const pw = pa.offsetWidth, ph = pa.offsetHeight, gap = 8;
      const top = p.bottom + gap + ph <= innerHeight - gap ? p.bottom + gap : p.top - gap - ph >= gap ? p.top - gap - ph : innerHeight - ph - gap;
      box(pa, Math.max(gap, Math.min(innerWidth - pw - gap, p.left + p.width / 2 - pw / 2)), top);
    }
    if (r) {
      // Just above the outline's top-left corner, so it covers nothing; inside the corner when the window's top or the
      // bar is in the way.
      const left = Math.max(r.left - 2, 4), th = tag.offsetHeight, tw = tag.offsetWidth, above = r.top - 4 - th;
      const bar = pa.hidden ? null : pa.getBoundingClientRect();
      const blocked = bar && bar.bottom > above && bar.top < above + th && bar.right > left && bar.left < left + tw;
      box(tag, left, above >= 4 && !blocked ? above : Math.min(Math.max(r.top + 4, 4), r.bottom - th));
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
      const bottom = Math.min(r.bottom, innerHeight, pillTop > r.top ? pillTop - 8 : Infinity);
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
      <svg class="run" hidden aria-hidden="true"><rect class="b" rx="4"/><rect class="l" rx="4" pathLength="100"/></svg>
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
      else if (t.dataset.a === 'prev') flip(-1);
      else if (t.dataset.a === 'next') flip(1);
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
