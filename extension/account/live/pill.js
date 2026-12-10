// Live (REN-2536, REN-2866): the picker and the bar, as Paul picked it (docs/picks/ren-2866-live-bar/b-field-palette.html,
// "Field and palette", Loop 01a238e9). The person points at an element of their own page and clicks it; a card under it
// holds a field and the actions as one recessed palette of icon-over-label keys; while it works a light travels the
// element's outline; then a pill holds the numbered versions, Compare, the gold Keep and a way out; Keep copies the
// version for their coding agent. The look is the app's and Loop's (the brand's brand.css, design-system/DESIGN.md), light
// or dark as the person's system is, as Loop follows it. Everything Live draws sits in one fixed root (`.impeccable-live`,
// its own shadow tree), so nothing on the page moves, and the page's own measurements leave it out (content-script.js `OWN`).
// Without Loop the pill only says what's missing, as a notice at the foot of the window (REN-3110); it never picks then.
// A classic script for the content world, loaded after sanitize, edits, capture and render; adds `pill`.
(() => {
  const L = globalThis.ImpeccableLive;
  if (L.pill) { L.pill.start(); return; }

  /** The actions Live draws, in the skill bar's order, with its icons (crates/live/src/vocabulary.rs). */
  const ACTIONS = [
    ['bolder', 'Bolder', '<rect x="6" y="12" width="4" height="7" rx="0.5"/><rect x="14" y="5" width="4" height="14" rx="0.5"/>'],
    ['quieter', 'Quieter', '<rect x="6" y="5" width="4" height="14" rx="0.5"/><rect x="14" y="12" width="4" height="7" rx="0.5"/>'],
    ['distill', 'Distill', '<path d="M4 5h16l-6 8v7l-4-2v-5z"/>'],
    ['polish', 'Polish', '<path d="M15 3l1 3 3 1-3 1-1 3-1-3-3-1 3-1z"/><path d="M7 13l.6 1.8 1.8.6-1.8.6-.6 1.8-.6-1.8-1.8-.6 1.8-.6z"/>'],
    ['typeset', 'Typeset', '<path d="M5 6h14"/><path d="M5 12h9"/><path d="M5 18h5"/>'],
    ['colorize', 'Colorize', '<circle cx="9" cy="10" r="5"/><circle cx="15" cy="10" r="5"/><circle cx="12" cy="15" r="5"/>'],
    ['layout', 'Layout', '<rect x="3" y="4" width="8" height="16" rx="0.5"/><rect x="13" y="4" width="8" height="7" rx="0.5"/><rect x="13" y="13" width="8" height="7" rx="0.5"/>'],
    ['delight', 'Delight', '<path d="M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2z"/>'],
    ['overdrive', 'Overdrive', '<path d="M13 3L5 13h5l-1 8 9-12h-6z"/>'],
  ];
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
  /**
   * Why Live stays quiet on this app (REN-3110, account/live/loop.js `notice`): what's missing and the one thing to do.
   * `code` is a command to copy; `act` a press the worker answers. `found` names the Loop that is installed.
   */
  const NOTICES = {
    absent: { line: 'Live needs Impeccable Loop.', code: 'npx impeccable loop install' },
    found: (loop) => ({ line: `Your Loop is for ${loop}. Switch this extension to ${loop} in Settings to use Live.`, act: ['settings', 'Open Settings'] }),
    closed: { line: 'Open Impeccable Loop to use Live.' },
    account: { line: 'Loop isn’t signed in to this account. Sign in to Loop with it to use Live.' },
    update: { line: 'Update Impeccable Loop to use Live.', code: 'npx impeccable loop update' },
    scope: { line: LINES.scope, act: ['sign-in', 'Sign in'] },
    // Loop's word: no designer bound for this app, so Loop's line never takes the page.
    none: { line: 'No designer for this app yet. In its repo, ask your coding agent to run:', code: 'npx impeccable designer' },
  };
  const noticeOf = (why) => {
    if (why?.designer === 'none') return { key: 'none', ...NOTICES.none };
    if (why?.found && ['production', 'staging', 'local'].includes(why.found)) return { key: 'found', ...NOTICES.found(why.found) };
    const n = ['absent', 'closed', 'account', 'update', 'scope'].includes(why?.loop) ? NOTICES[why.loop] : null;
    return n ? { key: why.loop, ...n } : null;
  };
  // Small stroked inline icons on a 24 grid (DESIGN.md, Shapes).
  const svg = (body) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
  const ICON = {
    go: svg('<path d="M5 12h14"/><path d="m13 6 6 6-6 6"/>'),
    check: svg('<path d="M5 12.5l4.5 4.5L19 7.5"/>'),
    x: svg('<path d="M7 7l10 10M17 7 7 17"/>'),
    cmp: svg('<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M12 3v18"/>'),
    grip: svg('<path d="m9 8-4 4 4 4M15 8l4 4-4 4"/>'),
  };

  // Tokens from the brand's brand.css (light and dark) and design-system/tokens.css (rules). The page can't
  // load the brand faces into this root, so Albert Sans and JetBrains Mono fall to their own stated stacks.
  const LIGHT = `--paper: oklch(97.8% 0 0); --float: oklch(100% 0 0); --raised-surface: oklch(100% 0 0); --field: oklch(100% 0 0);
      --inset: oklch(95% 0 0); --text: oklch(20% 0 0); --text-2: oklch(39% 0 0); --muted: oklch(48% 0 0);
      --rule-strong: oklch(13% 0 0 / .14); --control: oklch(56% 0 0); --hover: oklch(94% 0 0); --action: oklch(20% 0 0);
      --action-hover: oklch(30% 0 0); --on-action: oklch(100% 0 0); --focus: oklch(57% 0 0); --pick: oklch(85% .055 188);
      --pick-text: oklch(23% .025 188); --shade: oklch(13% 0 0 / .14); --cap-light: oklch(100% 0 0 / .85);`;
  const DARK = `--paper: oklch(17% 0 0); --float: oklch(26.5% 0 0); --raised-surface: oklch(32% 0 0); --field: oklch(20% 0 0);
      --inset: oklch(13% 0 0); --text: oklch(95% 0 0); --text-2: oklch(82% 0 0); --muted: oklch(73% 0 0);
      --rule-strong: oklch(100% 0 0 / .14); --control: oklch(66% 0 0); --hover: oklch(30% 0 0); --action: oklch(95% 0 0);
      --action-hover: oklch(88% 0 0); --on-action: oklch(13% 0 0); --focus: oklch(64% 0 0); --pick: oklch(38% .055 188);
      --pick-text: oklch(97% .01 188); --shade: oklch(0% 0 0 / .48); --cap-light: oklch(100% 0 0 / .12);`;
  const CSS = `
    :host { all: initial !important; position: fixed !important; inset: 0 !important; z-index: 2147483647 !important;
      pointer-events: none !important; contain: strict !important; display: block !important; }
    * { box-sizing: border-box; }
    .ui { ${LIGHT}
      --gold: oklch(84% .19 80.46); --on-gold: oklch(13% 0 0);
      --overlay: 0 3px 8px var(--shade), 0 18px 48px var(--shade); --raised: 0 1px 3px var(--shade), 0 5px 12px var(--shade);
      --cap: inset 0 1px 0 var(--cap-light), 0 1px 2px var(--shade); --well: inset 0 1px 3px var(--shade);
      --sans: "Albert Sans", "Avenir Next", "Helvetica Neue", Arial, sans-serif;
      --mono: "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
      font: 400 13px/20px var(--sans); color: var(--text); -webkit-font-smoothing: antialiased; }
    @media (prefers-color-scheme: dark) { .ui { ${DARK} } }
    .ui ::selection { background: var(--pick); color: var(--pick-text); }
    svg { width: 16px; height: 16px; flex: none; display: block; }
    [hidden] { display: none !important; }
    /* A picked picture is an ink ring with a paper halo, so it shows on any page. */
    .ring { position: fixed; border: 2px solid var(--text); border-radius: 4px; box-shadow: 0 0 0 1px var(--paper), inset 0 0 0 1px var(--paper); }
    .ring.rm { border-style: dashed; }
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
    /* The card (asking) and the pill (working, versions, kept): one float, its radius concentric with what it holds. */
    .card { background: var(--float); border: 1px solid var(--rule-strong); border-radius: 14px; box-shadow: var(--overlay); padding: 6px;
      width: min(600px, calc(100vw - 16px)); }
    /* One row where it fits; in a narrow window it wraps, so Keep and Discard never leave the screen. 23px is half a
       row, so a single row is still a pill. */
    .pill { display: flex; flex-wrap: wrap; justify-content: center; align-items: center; gap: 8px; background: var(--float);
      border: 1px solid var(--rule-strong); border-radius: 23px; box-shadow: var(--overlay); padding: 6px; white-space: nowrap; }
    .line { padding: 4px 6px 8px; color: var(--text); white-space: normal; }
    .top { display: flex; gap: 8px; align-items: center; }
    .inp { flex: 1; min-width: 0; height: 40px; padding: 0 12px; margin: 0; background: var(--field); color: var(--text);
      border: 1px solid var(--control); border-radius: 8px; box-shadow: var(--well); font: 400 14px/20px var(--sans); outline: none;
      caret-color: var(--text); }
    .inp::placeholder { color: var(--muted); opacity: 1; }
    .inp:focus { border-color: var(--text); }
    .k { appearance: none; border: 0; background: transparent; color: var(--text-2); font: 500 13px/20px var(--sans); cursor: pointer;
      display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 0; }
    .k:focus-visible { outline: 1.5px solid var(--focus); outline-offset: 2px; }
    .go { width: 40px; height: 40px; flex: none; border-radius: 8px; background: var(--action); color: var(--on-action); box-shadow: var(--cap); }
    .go:hover { background: var(--action-hover); }
    .palette { display: grid; grid-template-columns: repeat(9, 1fr); gap: 2px; margin-top: 6px; padding: 3px; border-radius: 8px;
      background: var(--inset); box-shadow: var(--well); }
    .tile { flex-direction: column; gap: 4px; height: 52px; border-radius: 5px; font: 500 11px/12px var(--sans); }
    .tile svg { width: 18px; height: 18px; }
    .tile:hover, .tile:focus-visible { background: var(--raised-surface); color: var(--text); box-shadow: var(--cap); }
    .strip { display: inline-flex; gap: 2px; padding: 3px; border-radius: 999px; background: var(--inset); box-shadow: var(--well); }
    .strip .k { height: 28px; min-width: 32px; padding: 0 12px; border-radius: 999px; font: 500 11px/16px var(--mono); letter-spacing: .04em;
      text-transform: uppercase; font-variant-numeric: tabular-nums; }
    .strip .k:hover { color: var(--text); }
    .strip .k[aria-pressed="true"] { background: var(--raised-surface); color: var(--text); box-shadow: var(--cap); }
    .key { height: 34px; padding: 0 14px 0 12px; border-radius: 999px; background: var(--raised-surface); color: var(--text);
      border: 1px solid var(--rule-strong); box-shadow: var(--cap); }
    .key[aria-pressed="true"] { background: var(--inset); box-shadow: var(--well); }
    /* The one gold key: the action we want taken here. Gold never wears an outline. */
    .keep { height: 34px; padding: 0 16px 0 12px; border-radius: 999px; background: var(--gold); color: var(--on-gold); font-weight: 600; }
    .keep:hover { filter: brightness(1.05); }
    .keep[disabled] { background: var(--inset); color: var(--muted); cursor: default; filter: none; }
    .quiet { height: 34px; min-width: 34px; border-radius: 999px; color: var(--muted); }
    .quiet:hover { background: var(--hover); color: var(--text); }
    .quiet.word { padding: 0 14px; color: var(--text-2); }
    .txt { padding: 0 6px 0 10px; color: var(--text); }
    .pill .mark { display: inline-flex; padding-left: 8px; color: var(--text); }
    /* The notice: what's missing, then its command or its one press, and a way to close it, in one row. In a narrow
       window the words and the close share the first row and the actions take the second; the words wrap. */
    .note { flex-wrap: nowrap; justify-content: flex-start; white-space: normal; }
    .note .txt { flex: 0 1 auto; min-width: 0; }
    .acts { display: inline-flex; flex: none; gap: 8px; align-items: center; }
    .cmd { padding: 0 10px; border-radius: 999px; background: var(--inset); box-shadow: var(--well); color: var(--text);
      font: 400 12px/34px var(--mono); white-space: nowrap; user-select: all; }
    @media (max-width: 640px) {
      .note { flex-wrap: wrap; border-radius: 18px; }
      .note .txt { flex: 1 1 0; padding-top: 6px; padding-bottom: 6px; align-self: flex-start; }
      .note .quiet { order: 1; }
      .note .acts { order: 2; flex: 1 0 100%; justify-content: flex-end; }
    }
    .was { position: fixed; background-repeat: no-repeat; background-color: var(--paper); }
    .cmp-h { position: fixed; width: 0; cursor: ew-resize; pointer-events: auto; touch-action: none; }
    .cmp-h::before { content: ""; position: absolute; top: 0; bottom: 0; left: -1px; width: 2px; background: var(--text);
      box-shadow: 0 0 0 1px var(--paper); }
    .cmp-h::after { content: ""; position: absolute; top: 0; bottom: 0; left: -14px; width: 28px; }
    .grip { position: absolute; top: 50%; left: 0; transform: translate(-50%, -50%); width: 32px; height: 32px; border-radius: 50%;
      background: var(--float); color: var(--text); display: grid; place-items: center; box-shadow: var(--overlay); z-index: 1; }
    @media (max-width: 480px) {
      .palette { grid-template-columns: repeat(5, 1fr); }
      .pill .label { display: none; }
      .pill .strip { flex: 1 0 100%; }
      .pill .strip .k { flex: 1 1 auto; }
      .key { padding: 0 10px; }
    }
    @media (pointer: coarse) { .k, .go { min-width: 44px; min-height: 44px; } .inp { height: 44px; } }
    @media (prefers-reduced-motion: reduce) { .run .l { animation: none; stroke-dasharray: none; opacity: .85; } }`;

  let host = null, $ = null, port = null, loop = 0;
  /**
   * mode: browsing (Loop owns the tab, site stays interactive), picking (hover outlines, a click picks), asking (the
   * field and the actions), working (the light travels), ready (the versions), and kept (the line after Keep, while the
   * next pick may start).
   */
  const S = { mode: 'off', hover: null, el: null, pick: null, action: null, versions: [], cur: 0, cmp: false,
    cx: 0.5, streaming: false, line: '', snap: null, fresh: 0, draw: 0, notice: null, copied: false };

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
        if (S.mode === 'working' || S.streaming) { S.streaming = false; fail('failed'); }
      });
    }
    port.postMessage(message);
  }

  let snapped = null;
  function heard(message) {
    if ('snap' in message) { snapped?.(message.snap); return; }
    // Events of a draw since stopped or replaced are not this one's.
    if (message.draw !== S.draw) return;
    if (message.variant) check(message.variant);
    else if (message.failed) { S.streaming = false; if (S.versions.length) settle(); else fail(message.failed); }
    else if (message.done) { S.streaming = false; settle(); }
  }

  /* ------------------------------ drawing versions ------------------------------ */

  /** Where an insert's versions go against the pick, in Loop's insert mode; else they replace it. */
  const inserting = () => (LP?.mode === 'insert' ? LP.place ?? 'after' : undefined);

  /** Shows the version on view again, or the element itself: after trying another one out of sight. */
  function showCurrent() {
    const v = S.versions[S.cur - 1];
    if (v) L.render.show(S.el, v, `live-${v.index}`, S.pick.urls, inserting());
    else L.render.restore();
  }

  /** Renders a variant and shows what was on view again, all in one task: nothing paints between. */
  function check(raw) {
    if (S.mode !== 'working' && S.mode !== 'ready') return;
    let v;
    try {
      v = { index: raw.index, css: raw.css ?? '', html: raw.edits ? L.edits.apply(S.pick.html, raw.edits).html : raw.html, raw };
      L.render.show(S.el, v, `live-${v.index}`, S.pick.urls, inserting());
    } catch {
      v = null;
    }
    showCurrent();
    if (v) {
      S.versions.push(v);
      S.fresh = S.versions.length;
      if (S.mode === 'working') { S.mode = 'ready'; S.cur = 1; showCurrent(); }
    }
    settle();
  }

  /** Once the stream ends, a draw with no rendered versions has failed. */
  function settle() {
    if (!S.streaming && !S.versions.length && S.mode === 'working') { fail('failed'); return; }
    draw();
  }

  function fail(why) {
    if (port) send({ stop: true });
    S.draw++; S.streaming = false;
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
    if (!host) return null;
    host.style.removeProperty('visibility');
    $.tag.style.visibility = $.run.style.visibility = '';
    if (!url || S.el !== el) return null;
    const vis = { left: Math.max(0, r.left), top: Math.max(0, r.top), right: Math.min(innerWidth, r.right), bottom: Math.min(innerHeight, r.bottom) };
    if (vis.right <= vis.left || vis.bottom <= vis.top) return null;
    return { url, vw: innerWidth, vh: innerHeight, dx: vis.left - r.left, dy: vis.top - r.top, x: vis.left, y: vis.top, w: vis.right - vis.left, h: vis.bottom - vis.top };
  }

  async function go(action, said) {
    const ask = said ?? $.pa.querySelector('.inp')?.value.trim() ?? '';
    if (!action && !ask) return;
    S.action = action; S.ask = ask; S.line = ''; S.versions = []; S.cur = 0; S.cmp = false;
    S.streaming = true;
    set('working');
    const draw = ++S.draw;
    S.snap = await takeSnap();
    if (S.draw !== draw || S.mode !== 'working') return;
    const { label, url, html, css } = S.pick;
    send({ draw: { id: draw, action, ask, pick: { label, url, html, css } } });
  }

  function stop() {
    // Instant's request stops whoever owns the tab; the designer's draw is Loop's to cancel.
    if (LP) dropDraw();
    if (port || !LP) send({ stop: true });
    S.draw++; S.streaming = false;
    L.render.restore();
    S.versions = []; S.cur = 0; S.cmp = false;
  }

  /* ------------------------------ the person's moves ------------------------------ */

  /** Where an insert goes against `el`, from the click (REN-2916): its top quarter before, its bottom quarter
   * after, else inside where it can hold children, else after. */
  const HOLDS_NONE = /^(?:area|base|br|col|embed|hr|img|input|link|meta|source|track|wbr|iframe|video|audio|canvas|svg|select|textarea|button|object|picture)$/;
  function placeOf(el, at) {
    const r = el.getBoundingClientRect();
    if (at && r.height > 0) {
      if (at.y < r.top + r.height / 4) return 'before';
      if (at.y > r.bottom - r.height / 4) return 'after';
    }
    const textOnly = el.children.length === 0 && el.textContent.trim() !== '';
    return HOLDS_NONE.test(el.localName) || textOnly ? 'after' : 'inside';
  }

  /** Makes `el` the selection, drawing nothing yet. */
  function take(el, at) {
    if (S.mode === 'working' || S.mode === 'ready') stop();
    selGen++;
    if (LP) { LP.removing = false; if (LP.offered) { LP.mode = 'pick'; LP.offered = false; } LP.place = LP.mode === 'insert' ? placeOf(el, at) : null; }
    S.el = el;
    S.pick = L.capture.capture(el);
    S.hover = null; S.line = ''; S.snap = null;
    if (LP) pinPick(S.pick);
    set('asking');
  }

  /**
   * With Loop: the pick as it would leave (a removal's element, an apply's original), serialized once, and its hash
   * (outbound.hash) for Loop's state. Loop pins the hash at a press and takes a keep only whose element hashes to it.
   */
  function pinPick(at) {
    const out = O().element(at.html, at.css, { secret: inSecret(), hidden: secretNames() });
    at.out = { html: out.html, css: out.css };
    at.hash = O().hash(at.out, Boolean(LP?.hashV2));
  }

  /**
   * At a press: the pick serialized again with the page's secret fields as they are now. The same bytes Loop pinned go
   * as they are; changed ones (a field marked secret since) are pinned anew and reported, and the press sends nothing,
   * so the next press is for bytes Loop holds.
   */
  function pinnedNow() {
    const at = S.pick;
    const was = at.hash;
    pinPick(at);
    if (at.hash === was) return at.out;
    draw();
    return null;
  }

  function pick(el, at) {
    take(el, at);
    // With Loop, the pick itself asks the designer for versions (steer null); Loop's line steers after. A note or a
    // removal only picks: Loop's line takes it from there. Instant draws once the line says what to change.
    if (loopOwned()) { if ((LP.mode === 'pick' || LP.mode === 'insert') && LP.engine === 'designer') loopDraw(null); else draw(); return; }
    if (startedByLoop) { draw(); return; }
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
    // What may run or load leaves here as it left the preview (REN-2931); the real links, forms and images stay. A patch
    // variant leaves as the html its edits made, as it was shown.
    const { html, css } = L.sanitize.source({ html: v.html, css: v.css }, S.pick.html, S.pick.urls);
    return [
      `Page: ${location.pathname}`,
      `Element: ${selector} (${label})`,
      ...(S.action ? [`Action: ${S.action}`] : []),
      ...(S.ask ? [`Ask: ${S.ask}`] : []),
      '',
      'HTML:', html,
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
    if (!v || LP || startedByLoop) return;
    // Nothing more is drawn once one is kept: the server stops paying for the rest.
    send({ stop: true });
    S.draw++; S.streaming = false; S.line = ''; S.cmp = false;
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

  /**
   * Delete on a pick (REN-3145): offers its removal. The pill takes remove mode with the pick kept; Loop's line follows
   * the state and shows its Remove key, whose confirm alone sends the removal to the designer. Nothing leaves from here.
   */
  function offerRemove() {
    if (!loopOwned() || LP.mode !== 'pick' || !S.el || !S.pick || LP.removing) return false;
    if (S.mode === 'working' || S.mode === 'ready') stop();
    LP.mode = 'remove'; LP.place = null; LP.offered = true;
    S.line = '';
    set('asking');
    return true;
  }

  /** Esc: one step back each time; in Loop-owned modes returns to browse, standalone closes. */
  function back() {
    // A removal offered by Delete goes back to the pick it was offered for.
    if (LP?.offered && LP.mode === 'remove' && S.el && !LP.removing) { LP.mode = 'pick'; LP.offered = false; draw(); }
    else if (S.mode === 'working' || S.mode === 'ready') discard();
    else if (S.mode === 'asking') {
      S.el = null; S.pick = null; S.line = '';
      if (LP) { LP.place = null; LP.removing = false; LP.offered = false; selGen++; }
      set('picking');
    } else if (loopOwned()) {
      if (LP.mode !== 'browse') {
        LP.mode = 'browse'; LP.place = null; LP.removing = false; LP.offered = false;
        S.hover = null; S.line = '';
        set('browsing');
      }
    } else close();
  }

  /* ------------------------------ page listeners ------------------------------ */

  const picking = () => (!startedByLoop || loopOwned()) && (!LP || LP.mode !== 'browse') && (S.mode === 'picking' || S.mode === 'kept');
  // Only the person's own input acts: an event the page made up (`isTrusted` false) is never Live's.
  function onMove(e) {
    if (!e.isTrusted) return;
    // Where the pointer is, in every mode: words spoken after a let-go take what is under it now (REN-2869).
    S.point = [e.clientX, e.clientY];
    if (!picking()) { if (S.hover) { S.hover = null; draw(); } return; }
    const el = ours(e) ? null : e.target;
    if (el !== S.hover) { S.hover = pickable(el) ? el : null; draw(); }
  }
  // While picking, the page never hears the press that picks: no link opens, no button runs.
  function onPress(e) {
    if (!e.isTrusted || !picking() || ours(e) || !pickable(e.target)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.type === 'click') pick(e.target, { x: e.clientX, y: e.clientY });
  }
  function onKey(e) {
    // A notice, browse mode, or paused Loop ownership takes no keys of the page's: clicks and Escape stay the page's.
    if (!e.isTrusted || S.mode === 'off' || S.mode === 'notice' || S.mode === 'browsing' || (startedByLoop && !loopOwned())) return;
    // The root is closed, so the page's event path stops at the host: what has focus inside it says where the key went.
    // In the page, the path's first node is the field inside any open shadow root of its own (a web component's input).
    const inner = e.target === host ? $.root.activeElement : e.composedPath()[0];
    // A focused custom element whose root is closed may hold a field we can't see: its keys are its own.
    const sealed = inner !== host && inner instanceof Element && inner.localName.includes('-') && !inner.shadowRoot && inner.getRootNode().activeElement === inner;
    const field = sealed || (inner instanceof Element && (inner.matches('input, textarea, select') || inner.isContentEditable));
    let handled = true;
    if (e.key === 'Escape') back();
    else if ((e.key === 'Delete' || e.key === 'Backspace') && !field && !e.metaKey && !e.ctrlKey && !e.altKey) handled = offerRemove();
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
    const busy = S.streaming;
    let h = '';
    if (S.mode === 'asking') {
      // The field and Go, then every action as a key in one recessed palette: a press draws at once with what is typed.
      h = `<form class="card">${S.line ? `<div class="line" role="status">${esc(S.line)}</div>` : ''}<div class="top">
        <input class="inp" placeholder="Describe a change" aria-label="Describe a change" autocomplete="off" value="${esc(S.ask ?? '')}">
        <button class="k go" data-a="go" aria-label="Go">${ICON.go}</button></div>
        <div class="palette" role="group" aria-label="Actions">${ACTIONS.map(([a, label, icon]) =>
          `<button type="button" class="k tile" data-go="${esc(a)}">${svg(icon)}<span>${esc(label)}</span></button>`).join('')}</div></form>`;
    } else if (S.mode === 'working') {
      h = `<div class="pill"><span class="txt" role="status">${esc(S.action ? `Making it ${S.action}` : 'Making your change')}</span><button type="button" class="k quiet word" data-a="stop">Stop</button></div>`;
    } else if (S.mode === 'ready') {
      const strip = ['Original', ...S.versions.map((_, i) => String(i + 1))].map((label, i) => `<button type="button" class="k" data-v="${i}"
        aria-pressed="${S.cur === i}" aria-label="${esc(i ? `Version ${i}` : 'Original')}">${esc(label)}</button>`).join('');
      h = `<div class="pill" aria-busy="${busy}">${S.line ? `<span class="txt" role="status">${esc(S.line)}</span>` : ''}
        <div class="strip" role="group" aria-label="Versions">${strip}</div>
        ${S.snap ? `<button type="button" class="k key" data-a="cmp" aria-pressed="${S.cmp}" aria-label="Compare">${ICON.cmp}<span class="label">Compare</span></button>` : ''}
        <button type="button" class="k keep" data-a="keep" ${S.cur ? '' : 'disabled'}>${ICON.check}Keep</button>
        <button type="button" class="k quiet" data-a="discard" aria-label="Discard">${ICON.x}</button></div>`;
    } else if (S.mode === 'kept') {
      h = `<div class="pill" role="status"><span class="mark">${ICON.check}</span><span class="txt">Copied for your coding agent</span></div>`;
    } else if (S.mode === 'notice') {
      const n = S.notice;
      const acts = n.code ? `<code class="cmd">${esc(n.code)}</code><button type="button" class="k key" data-a="copy">${esc(S.copied || 'Copy')}</button>`
        : n.act ? `<button type="button" class="k key" data-a="${esc(n.act[0])}">${esc(n.act[1])}</button>` : '';
      h = `<div class="pill note"><span class="txt" role="status">${esc(n.line)}</span>${acts ? `<span class="acts">${acts}</span>` : ''}
        <button type="button" class="k quiet" data-a="close" aria-label="Close">${ICON.x}</button></div>`;
    }
    // Only a new mode or new versions refresh the pill: typing and focus stay where they are.
    const loopBar = Boolean(LP) || startedByLoop;
    const key = `${S.mode}|${S.line}|${S.versions.length}|${S.cur}|${S.cmp}|${busy}|${S.action}|${Boolean(S.snap)}|${loopBar}|${S.notice?.line}|${S.copied}`;
    if (pa.dataset.key !== key) {
      const focused = $.root.activeElement?.dataset?.v ?? $.root.activeElement?.dataset?.a;
      pa.dataset.key = key;
      pa.innerHTML = h;
      pa.hidden = !h || (S.mode !== 'notice' && loopBar);
      if (focused) pa.querySelector(`[data-v="${focused}"], [data-a="${focused}"]`)?.focus({ preventScroll: true });
      S.fresh = 0;
    }
    $.run.toggleAttribute('hidden', !(busy && (S.mode === 'working' || S.mode === 'ready')));
    $.ring.classList.toggle('rm', Boolean(LP?.removing));
    $.cmpL.textContent = `Version ${S.cur}`;
    place();
    if (loopOwned()) report();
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
    if (S.el && !S.el.isConnected && !document.querySelector('[data-live-variant]')) { S.el = null; S.pick = null; set(LP?.mode === 'browse' ? 'browsing' : 'picking'); }
    const anchor = picking() ? S.hover : shownRoot();
    const pinned = S.mode === 'kept' ? S.el : anchor;
    const r = anchor?.getBoundingClientRect();
    // The light travels the outline while drawing; the outline itself steps aside for it and for Compare.
    ring.hidden = !r || S.cmp || !run.hasAttribute('hidden');
    tag.hidden = !r || S.cmp;
    if (r) {
      // The picked ring: 2px of ink just outside the element, with a paper halo so it reads on any page.
      const w = r.width + 4, h = r.height + 4;
      box(ring, r.left - 2, r.top - 2, w, h);
      tag.textContent = picking() ? labelOf(anchor) : S.pick?.label ?? '';
      box(run, r.left - 2, r.top - 2, w, h);
      run.setAttribute('width', w); run.setAttribute('height', h);
      for (const rect of run.querySelectorAll('rect')) {
        rect.setAttribute('x', 1); rect.setAttribute('y', 1); rect.setAttribute('width', Math.max(0, w - 2)); rect.setAttribute('height', Math.max(0, h - 2));
      }
    }
    // A notice belongs to no element: it sits centred at the foot of the window.
    if (S.mode === 'notice' && !pa.hidden) box(pa, Math.max(8, (innerWidth - pa.offsetWidth) / 2), innerHeight - pa.offsetHeight - 16);
    const p = pinned?.getBoundingClientRect();
    if (p && !pa.hidden) {
      // As the skill's bar: 8px under the element, else 8px over it, else held at the bottom of the window.
      const pw = pa.offsetWidth, ph = pa.offsetHeight, gap = 8;
      // Whichever side it takes, it stays inside the window: an element scrolled out of view never takes the bar with it.
      const side = p.bottom + gap + ph <= innerHeight - gap ? p.bottom + gap : p.top - gap - ph >= gap ? p.top - gap - ph : innerHeight - ph - gap;
      const top = Math.max(gap, Math.min(innerHeight - ph - gap, side));
      box(pa, Math.max(gap, Math.min(innerWidth - pw - gap, p.left + p.width / 2 - pw / 2)), top);
    }
    if (r) {
      // Just above the outline's top-left corner, so it covers nothing; inside the corner when the window's top or the
      // bar is in the way.
      const left = Math.max(r.left - 2, 4), th = tag.offsetHeight, tw = tag.offsetWidth, above = r.top - 6 - th;
      const bar = pa.hidden ? null : pa.getBoundingClientRect();
      const blocked = bar && bar.bottom > above && bar.top < above + th && bar.right > left && bar.left < left + tw;
      box(tag, left, above >= 4 && !blocked ? above : Math.min(Math.max(r.top + 4, 4), r.bottom - th));
    }
    // Compare: the original's pixels over the version, clipped at the handle, which stops above the pill. The picture
    // stays inside the version's box: a version shorter or narrower than the original never has it hanging past its edge.
    // A taller version gets the original's side filled to its full height with paper, so none of the version shows
    // through where the original had nothing.
    const comparing = S.cmp && S.cur > 0 && S.snap && r;
    was.hidden = cmpH.hidden = cmpO.hidden = cmpL.hidden = !comparing;
    if (comparing) {
      const s = S.snap;
      const x = r.left + S.cx * r.width;
      const ww = Math.max(0, r.width - s.dx), wh = Math.max(0, r.height - s.dy);
      box(was, r.left + s.dx, r.top + s.dy, ww, wh);
      // The tab's picture holds the whole page: paper is laid over all of it past the original's own box.
      const paper = 'linear-gradient(var(--paper), var(--paper))';
      was.style.backgroundImage = `${paper}, ${paper}, url("${s.url}")`;
      was.style.backgroundSize = `100% 100%, 100% 100%, ${s.vw}px ${s.vh}px`;
      was.style.backgroundPosition = `0 ${s.h}px, ${s.w}px 0, ${-s.x}px ${-s.y}px`;
      was.style.clipPath = `inset(0 ${Math.max(0, r.left + s.dx + ww - x)}px 0 0)`;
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

  /* ------------------------------- Loop (REN-2916) ------------------------------- */

  // Loop's line stands in for the bar once Loop owns this tab, and only the worker says so (account/live/loop.js).
  // Across blur or lease lapse, Loop pauses ownership without unhiding the standalone bar or wiping landed versions;
  // hard close (disconnect, account change, navigation) restores the DOM and unmounts cleanly.
  let LP = null; // { active, ownerGen, until, drawId, ids: the designer's versions' ids, by number, last, rev, mode, engine, drewWith, place, removing, offered }
  let startedByLoop = false;
  const loopOwned = () => Boolean(LP?.active);
  let selGen = 0;
  let leaseTimer = 0;
  const O = () => L.outbound;
  /** The picked element sits in a password, card or one-time-code field: nothing of it names the secret. */
  const inSecret = () => { for (let el = S.el; el; el = el.parentElement) if (O()?.isSecret(el)) return true; return false; };
  /**
   * Every id and class in a secret field the pick touches, read from the page itself (the capture's HTML may be cut
   * short): the whole field the pick sits in, and every secret field inside the pick. CSS naming them doesn't leave.
   */
  const secretNames = () => {
    const names = new Set();
    const add = (root) => {
      for (const el of [root, ...root.querySelectorAll('*')]) {
        if (el.id) names.add(`#${el.id}`);
        for (const c of el.classList) names.add(`.${c}`);
      }
    };
    let around = null;
    for (let el = S.el; el; el = el.parentElement) if (O()?.isSecret(el)) around = el;
    if (around) add(around);
    for (const el of S.el?.querySelectorAll('*') ?? []) if (O()?.isSecret(el)) add(el);
    return names;
  };

  function stateNow() {
    const r = S.el?.isConnected ? S.el.getBoundingClientRect() : null;
    return {
      selGen, mode: LP?.mode ?? (S.mode === 'off' || S.mode === 'notice' || S.mode === 'browsing' ? 'browse' : 'pick'),
      engine: LP?.engine ?? 'designer',
      pick: S.el && S.pick ? { name: inSecret() ? S.el.localName : S.pick.label, ...(S.pick.hash ? { hash: S.pick.hash } : {}), ...(r ? { rect: { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) } } : {}),
        ...(LP?.mode === 'insert' && LP.place ? { place: LP.place } : {}) } : null,
      // For the worker's picture of a note: the screen the rect is measured in. Loop never sees it.
      viewport: { w: innerWidth, h: innerHeight },
      // `dropped`: how many of a version's style rules didn't make it onto the page; Loop's line says some didn't apply.
      versions: LP ? ids().map((vid, i) => ({ id: vid, n: i + 1, ...(S.versions[i]?.dropped ? { dropped: S.versions[i].dropped } : {}) })) : [],
      shownVariantId: LP && S.cur ? ids()[S.cur - 1] ?? null : null,
      // Instant draws here, in the pill: Loop's line shows it working as it shows the designer's, until the last version
      // lands, with each landed one in `versions` meanwhile (REN-2868).
      ...(LP?.drewWith === 'instant' && S.streaming ? { working: `instant-${S.draw}` } : {}),
    };
  }

  function report() {
    if (!loopOwned()) return;
    const state = stateNow();
    const key = JSON.stringify(state);
    if (key === LP.last) return;
    LP.last = key;
    LP.rev++;
    chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, state: { ...state, rev: LP.rev } } }).catch(() => undefined);
  }

  /** The versions' ids as Loop knows them: the designer's own, or Instant's, named by its draw and number. */
  const ids = () => (LP?.drewWith === 'instant' ? S.versions.map((_, i) => `instant-${S.draw}-${i + 1}`) : LP?.ids ?? []);

  /** Lets go of the designer's draw: Loop is told, and its versions leave the page. */
  function dropDraw() {
    if (!LP) return;
    if (LP.drawId && LP.active) chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, cancel: LP.drawId } }).catch(() => undefined);
    LP.drawId = null;
    LP.ids = [];
  }

  function own(ownerGen, ms, hashV2 = false) {
    startedByLoop = true;
    const nextV2 = Boolean(hashV2);
    // The same active ownership again: only its deadline moves.
    if (LP?.active && LP.ownerGen === ownerGen) { LP.until = Date.now() + ms; return; }
    if (LP) {
      // Refocus or new ownership on the same document: preserve pick, landed versions, mode and engine; cancel only an in-flight draw.
      if (S.mode === 'working') {
        dropDraw();
        if (port && S.streaming) send({ stop: true });
        S.draw++; S.streaming = false; S.versions = []; S.cur = 0; S.cmp = false;
        L.render.restore();
        S.mode = S.el ? 'asking' : LP.mode === 'browse' ? 'browsing' : 'picking';
      }
      const rehash = Boolean(LP.hashV2) !== nextV2;
      LP.active = true;
      LP.ownerGen = ownerGen;
      LP.until = Date.now() + ms;
      LP.last = '';
      LP.rev = 0;
      // Any in-flight removal from a prior ownership had its keepAck dropped on release; never leave Remove wedged.
      LP.removing = false;
      LP.hashV2 = nextV2;
      if (S.el && !S.el.isConnected && !document.querySelector('[data-live-variant]')) {
        S.el = null; S.pick = null; S.versions = []; S.cur = 0; S.cmp = false;
        S.mode = LP.mode === 'browse' ? 'browsing' : 'picking';
      } else if (S.el && S.pick && (!S.pick.hash || rehash)) {
        pinPick(S.pick);
      }
      clearInterval(leaseTimer);
      leaseTimer = setInterval(() => { if (LP?.active && Date.now() > LP.until) pauseLoop(); }, 500);
      if (!host) mount();
      draw();
      return;
    }
    // Instant's own standalone versions aren't Loop's: they go when Loop first takes the tab.
    if (S.mode === 'working' || S.mode === 'ready') {
      stop();
      S.draw++; S.streaming = false; S.versions = []; S.cur = 0; S.cmp = false;
      L.render.restore();
    }
    LP = { active: true, ownerGen, until: Date.now() + ms, drawId: null, ids: [], last: '', rev: 0, mode: 'browse', engine: 'designer', drewWith: null, place: null, removing: false, offered: false, hashV2: nextV2 };
    clearInterval(leaseTimer);
    leaseTimer = setInterval(() => { if (LP?.active && Date.now() > LP.until) pauseLoop(); }, 500);
    if (!host) mount();
    S.notice = null;
    // A pick made while Loop didn't own the tab is pinned now, so its state carries the hash a press needs.
    if (S.el && S.pick) { pinPick(S.pick); LP.mode = 'pick'; set('asking'); return; }
    set('browsing');
  }

  /** Blur / tab switch / lease lapse: drop active ownership without unhiding the standalone bar or wiping landed versions. */
  function pauseLoop() {
    if (!LP?.active) return;
    clearInterval(leaseTimer);
    LP.active = false;
    LP.ownerGen = null;
    LP.until = 0;
    LP.last = '';
    LP.removing = false;
    S.hover = null;
    if (S.streaming) {
      if (port) send({ stop: true });
      S.streaming = false;
    }
    if (S.mode === 'working') {
      if (LP.drewWith === 'designer') LP.drawId = null;
      S.draw++;
      S.mode = S.el ? 'asking' : LP.mode === 'browse' ? 'browsing' : 'picking';
    }
    draw();
  }

  /** Hard teardown (disconnect, account change, navigation): restore the DOM and unmount cleanly, never showing the standalone bar. */
  function teardownLoop() {
    if (!LP && !startedByLoop) return;
    clearInterval(leaseTimer);
    LP = null;
    startedByLoop = false;
    close();
  }

  /** A draw by the person's own designer, for the picked element, with Loop's steer: what leaves is serialized first. */
  function loopDraw(steer) {
    if (!S.el || !S.pick) return 'stale';
    dropDraw();
    LP.drewWith = 'designer';
    S.draw++; S.streaming = true; S.versions = []; S.cur = 0; S.cmp = false; S.line = '';
    L.render.restore();
    set('working');
    const out = O().element(S.pick.html, S.pick.css, { secret: inSecret(), hidden: secretNames() });
    const element = { name: inSecret() ? S.el.localName : S.pick.label, html: out.html, css: out.css };
    const at = S.draw;
    const gen = LP.ownerGen;
    chrome.runtime.sendMessage({ liveLoop: { ownerGen: gen, draw: { element, steer } } }).then((r) => {
      if (!LP?.active || LP.ownerGen !== gen || S.draw !== at) return;
      if (r?.ok) { LP.drawId = r.drawId; draw(); } else fail('failed');
    }, () => { if (LP?.active && S.draw === at) fail('failed'); });
    return 'done';
  }

  /** The designer's versions, rendered as data through the sanitizer and wrapper, as Instant's are. */
  function loopVersions({ drawId, variants }) {
    if (drawId !== LP.drawId || S.mode !== 'working') return;
    const sorted = [...variants].sort((a, b) => a.n - b.n);
    // Each version's dropped count now, not only when it's shown: Loop's line hears about every version at once.
    S.versions = sorted.map((v, i) => ({ index: i, html: v.html, css: v.css ?? '', raw: { html: v.html, css: v.css ?? '' },
      dropped: L.sanitize.scoped(v.css ?? '', `count-${i}`, S.pick.urls).dropped }));
    LP.ids = sorted.map((v) => v.id);
    S.streaming = false;
    S.mode = 'ready'; S.cur = 1;
    showCurrent();
    draw();
  }

  /** The destination's answer to a removal: refused, the element stays as it was; else it collapses, and the line says where it went. */
  function removed(outcome, atGen) {
    // Only for the pick it was sent for: an answer that comes after another pick changes nothing.
    if (!LP?.removing || LP.removing !== atGen || atGen !== selGen || !S.el) return;
    LP.removing = false;
    // A removal Delete offered ends back in picking, as it started.
    if (LP.offered) { LP.mode = 'pick'; LP.offered = false; }
    if (outcome !== 'refused') { S.el.style.setProperty('display', 'none', 'important'); S.el = null; S.pick = null; set(LP.mode === 'browse' ? 'browsing' : 'picking'); return; }
    draw();
  }

  /** A command from Loop's line, run only for the selection it was sent for. */
  function loopCmd(cmd, atGen) {
    if (atGen !== selGen) return { outcome: 'stale' };
    if (cmd.kind === 'mode') {
      // A new mode starts from nothing picked (selGen moves on), and no draw carries over.
      if (S.mode === 'working' || S.mode === 'ready') stop();
      selGen++;
      LP.mode = cmd.mode; LP.place = null; LP.removing = false; LP.offered = false;
      S.el = null; S.pick = null; S.hover = null; S.line = '';
      set(cmd.mode === 'browse' ? 'browsing' : 'picking');
      return { outcome: 'done' };
    }
    if (cmd.kind === 'engine') { LP.engine = cmd.engine; draw(); return { outcome: 'done' }; }
    if (cmd.kind === 'place') {
      if (LP.mode !== 'insert' || !S.el) return { outcome: 'stale' };
      LP.place = cmd.place;
      if (S.cur) showCurrent();
      draw();
      return { outcome: 'done' };
    }
    if (cmd.kind === 'remove') {
      // What leaves is the pick as pinned, checked again against the page's secret fields now (pinnedNow).
      if (LP.mode !== 'remove' || !S.el || !S.pick?.hash || LP.removing) return { outcome: 'stale' };
      const out = pinnedNow();
      if (!out) return { outcome: 'stale' };
      LP.removing = selGen;
      draw();
      return { outcome: 'done', element: { name: inSecret() ? S.el.localName : S.pick.label, html: out.html, css: out.css }, hash: S.pick.hash };
    }
    // Point and speak (REN-2869): words with nothing picked take the element under the pointer as they arrive (the page
    // may have scrolled since the pointer last moved), as a click would, and draw once, with the words.
    if (cmd.kind === 'steer' && !S.el && S.point && LP.mode === 'pick' && String(cmd.text ?? '').trim()) {
      const under = document.elementFromPoint(...S.point);
      if (pickable(under)) take(under);
    }
    if (cmd.kind === 'steer' && LP.engine === 'instant') {
      if (!S.el || !S.pick || !String(cmd.text ?? '').trim()) return { outcome: 'stale' };
      LP.drewWith = 'instant';
      void go(null, String(cmd.text).trim());
      return { outcome: 'done' };
    }
    if (cmd.kind === 'steer') return { outcome: loopDraw(cmd.text) };
    if (cmd.kind === 'letGo') {
      dropDraw();
      if (port) send({ stop: true });
      S.draw++; S.streaming = false; S.versions = []; S.cur = 0; S.cmp = false; S.el = null; S.pick = null; S.line = '';
      L.render.restore();
      set(LP.mode === 'browse' ? 'browsing' : 'picking');
      return { outcome: 'done' };
    }
    const original = cmd.variantId === 'original' || cmd.variantId === '';
    const at = original ? 0 : ids().indexOf(cmd.variantId) + 1;
    if (!original && at === 0) return { outcome: 'stale' };
    if (cmd.kind === 'version') {
      S.cur = at;
      if (at) showCurrent(); else L.render.restore();
      draw();
      return { outcome: 'done' };
    }
    if (cmd.kind === 'keep' && LP.drewWith === 'instant') {
      // Instant's version goes to the designer to write: the version itself, serialized as a draw's element is.
      if (!at || S.mode !== 'ready' || !S.pick?.hash) return { outcome: 'stale' };
      // The element as it was, as pinned and checked again (pinnedNow): what the agent finds in the source and replaces.
      const was = pinnedNow();
      if (!was) return { outcome: 'stale' };
      S.cur = at; showCurrent();
      const v = S.versions[at - 1];
      const kept = L.sanitize.source({ html: v.html, css: v.css }, S.pick.html, S.pick.urls);
      const out = O().element(kept.html, kept.css ?? '', { secret: inSecret(), hidden: secretNames() });
      const name = inSecret() ? S.el.localName : S.pick.label;
      S.line = 'Sent to your agent';
      draw();
      return { outcome: 'done', element: { name, html: out.html, css: out.css }, original: { name, html: was.html, css: was.css }, hash: S.pick.hash };
    }
    if (cmd.kind === 'keep') {
      // Only the draw the worker approved: a newer draw since is another Keep.
      if (!at || !LP.drawId || cmd.drawId !== LP.drawId) return { outcome: 'stale' };
      S.cur = at; showCurrent();
      // The worker sends it to the designer; the version stays on the page until the designer says it applied it.
      S.line = 'Sent to your agent';
      draw();
      return { outcome: 'done', drawId: LP.drawId };
    }
    return { outcome: 'refused' };
  }

  // Only the worker reaches this listener (a page can't send to an extension's content world).
  globalThis.chrome?.runtime?.onMessage?.addListener((message, sender, reply) => {
    const m = message?.liveLoop;
    if (!m || sender.id !== chrome.runtime.id || sender.tab) return false;
    // What's picked, for Loop's first snapshot: asked of any open pill, owned or not; it changes nothing.
    if (m.report) { reply({ state: stateNow() }); return false; }
    // Why Live stays quiet here, or null to take it away (live/worker.js `notice`).
    if ('notice' in m) { notice(m.notice); reply({ ok: true }); return false; }
    if (m.own === true) { own(m.ownerGen, m.until, m.hashV2); reply({ ok: true }); return false; }
    // Past its own clock, the lease is over whatever arrives: nothing runs, and it isn't renewed back to life.
    if (LP?.active && Date.now() > LP.until) pauseLoop();
    if (m.own === false) {
      if (m.reason === 'close') {
        if (LP?.ownerGen === m.ownerGen || (!LP?.active && startedByLoop)) teardownLoop();
      } else if (LP?.active && LP.ownerGen === m.ownerGen) {
        pauseLoop();
      }
      reply({ ok: true });
      return false;
    }
    if (!LP?.active || m.ownerGen !== LP.ownerGen) { reply({ ok: false, outcome: 'refused' }); return false; }
    if (m.renew) { LP.until = Date.now() + m.until; reply({ ok: true }); return false; }
    if (m.cmd) reply(loopCmd(m.cmd, m.selGen));
    else if (m.versions) { loopVersions(m.versions); reply({}); }
    else if (m.drawRefused) { if (m.drawRefused.drawId === LP.drawId) { LP.drawId = null; fail('failed'); } reply({}); }
    else if (m.keepAck?.op === 'remove') { removed(m.keepAck.outcome, m.keepAck.selGen); reply({}); }
    else if (m.keepAck && m.keepAck.drawId !== LP.drawId) reply({});
    else if (m.keepAck) { S.line = m.keepAck.outcome === 'applied' ? 'Applied' : m.keepAck.outcome === 'refused' ? 'Your agent didn’t take it' : 'Sent to your agent'; draw(); reply({}); }
    else reply({});
    return false;
  });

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
      else if (t.dataset.v) { S.cur = Number(t.dataset.v); if (!S.cur) S.cmp = false; S.fresh = 0; showCurrent(); draw(); }
      else if (t.dataset.a === 'stop') discard();
      else if (t.dataset.a === 'discard') discard();
      else if (t.dataset.a === 'keep') keep();
      else if (t.dataset.a === 'cmp') toggleCompare();
      else if (S.mode === 'notice') pressNotice(t.dataset.a);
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
    if (LP) {
      // Loop's ownership ends with the pill: the worker hears it, and the designer's draw is cancelled.
      dropDraw();
      if (LP.active) chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, closed: true } }).catch(() => undefined);
      clearInterval(leaseTimer);
      LP = null;
    }
    startedByLoop = false;
    if (S.streaming) send({ stop: true });
    L.render.restore();
    cancelAnimationFrame(loop);
    removeEventListener('pointermove', onMove, true);
    S.point = null;
    for (const type of PRESSES) removeEventListener(type, onPress, true);
    removeEventListener('keydown', onKey, true);
    host?.remove();
    host = null;
    $ = null;
    port?.disconnect();
    port = null;
    Object.assign(S, { mode: 'off', hover: null, el: null, pick: null, versions: [], cur: 0, cmp: false, streaming: false, line: '', snap: null, draw: S.draw + 1, notice: null, copied: false });
  }

  function start() {
    if (!host) mount();
    // A notice gives way the moment Live starts: what it asked for is done.
    if (S.mode === 'off' || S.mode === 'notice') { S.notice = null; set('picking'); }
  }

  /**
   * Says why Live stays quiet (the worker's `notice`, REN-3110), without picking: null takes it away. Never over a pill
   * in use.
   */
  function notice(why) {
    const n = noticeOf(why);
    if (!n) { if (S.mode === 'notice') close(); return; }
    if (S.mode !== 'off' && S.mode !== 'notice') return;
    if (S.notice?.line !== n.line) S.copied = false;
    S.notice = n;
    if (!host) mount();
    set('notice');
  }

  /** The notice's presses: Copy here, Settings and Sign in by the worker; Close, remembered on this app for the session. */
  function pressNotice(a) {
    const n = S.notice;
    if (a === 'copy') {
      // The button says how it went for a moment: copied, or not, so the person selects the command themselves.
      void copy(n.code).then((how) => {
        if (S.notice !== n) return;
        S.copied = how === 'copied' ? 'Copied' : 'Couldn’t copy';
        draw();
        setTimeout(() => { if (S.notice === n) { S.copied = false; draw(); } }, 1600);
      });
    } else if (a === 'settings' || a === 'sign-in') send({ notice: a });
    else if (a === 'close') { send({ notice: 'closed', key: n.key }); close(); }
  }

  /** `root()`: the pill's shadow root, for this world's own tests; the page never sees this object. */
  L.pill = { start, close, notice, root: () => $?.root ?? null };
  // Put there for a notice (live/worker.js `notice`), it waits for one rather than picking.
  if (L.quiet) delete L.quiet;
  else start();
})();
