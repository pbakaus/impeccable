// Live: the in-extension compact bar (global bottom mode capsule + single-row contextual bar + 3x3 action popover).
// Everything Live draws sits in one fixed closed shadow root (`.impeccable-live`), following system light/dark appearance
// automatically so nothing on the host page moves and page measurements exclude it (content-script.js `OWN`).
// Starts in Browse mode when Loop attaches to a local app tab so clicks and Escape stay the site's until a mode is chosen.
// A classic script for the content world, loaded after sanitize, edits, capture, render and outbound; adds `pill`.
(() => {
  const L = globalThis.ImpeccableLive;
  if (L.pill) { L.pill.start(); return; }

  /**
   * What the page shows in the pick's place: a version, or the original. `viewGen` moves on every real change, so a
   * check that ran while the view changed, even and back, is never taken as the original's (render.js steps the
   * original aside, and a version keeping its id answers to its selector meanwhile).
   */
  let onScreen = null;
  let viewGen = 0;
  const showView = (el, v, key, ...rest) => { viewGen++; onScreen = key; return L.render.show(el, v, key, ...rest); };
  const restoreView = () => { if (onScreen !== null) { viewGen++; onScreen = null; } L.render.restore(); };

  /** The canonical Impeccable sub-commands, in the skill bar's order with its stroked icons. */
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
  const ACTION_IDS = new Set(ACTIONS.map(([a]) => a));
  const actionLabel = (id) => ACTIONS.find(([k]) => k === id)?.[1] ?? '';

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

  const NOTICES = {
    absent: { line: 'Live needs Impeccable Loop.', code: 'npx impeccable loop install' },
    found: (loop) => ({ line: `Your Loop is for ${loop}. Switch this extension to ${loop} in Settings to use Live.`, act: ['settings', 'Open Settings'] }),
    closed: { line: 'Open Impeccable Loop to use Live.' },
    account: { line: 'Loop isn’t signed in to this account. Sign in to Loop with it to use Live.' },
    update: { line: 'Update Impeccable Loop to use Live.', code: 'npx impeccable loop update' },
    scope: { line: LINES.scope, act: ['sign-in', 'Sign in'] },
    none: { line: 'No designer for this app yet. In its repo, ask your coding agent to run:', code: 'npx impeccable designer' },
  };
  const noticeOf = (why) => {
    if (why?.designer === 'none') return { key: 'none', ...NOTICES.none };
    if (why?.found && ['production', 'staging', 'local'].includes(why.found)) return { key: 'found', ...NOTICES.found(why.found) };
    const n = ['absent', 'closed', 'account', 'update', 'scope'].includes(why?.loop) ? NOTICES[why.loop] : null;
    return n ? { key: why.loop, ...n } : null;
  };

  const svg = (body) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
  const BRAND = '<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M5 2.5H13.5L5.5 21.5H5Q2.5 21.5 2.5 19V5Q2.5 2.5 5 2.5Z"/><path d="M16.5 2.5H19Q21.5 2.5 21.5 5V19Q21.5 21.5 19 21.5H8.5Z"/></svg>';
  const ICON = {
    go: svg('<path d="M5 12h14"/><path d="m13 6 6 6-6 6"/>'),
    check: svg('<path d="M5 12.5l4.5 4.5L19 7.5"/>'),
    x: svg('<path d="M7 7l10 10M17 7 7 17"/>'),
    cmp: svg('<rect x="3.5" y="5" width="17" height="14" rx="2"/><path d="M12 3v18"/>'),
    grip: svg('<path d="m9 8-4 4 4 4M15 8l4 4-4 4"/>'),
    prev: svg('<path d="M15 6l-6 6 6 6"/>'),
    next: svg('<path d="M9 6l6 6-6 6"/>'),
    chev: svg('<path d="M6 9l6 6 6-6"/>'),
    edit: svg('<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>'),
    pick: svg('<circle cx="12" cy="12" r="9"/><path d="M22 12h-4M6 12H2M12 6V2M12 22v-4"/>'),
    insert: svg('<path d="M12 5v14M5 12h14"/>'),
    remove: svg('<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"/>'),
    note: svg('<path d="M21 15a2 2 0 0 1-2 2H8l-5 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>'),
    sun: svg('<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41"/>'),
    moon: svg('<path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/>'),
  };

  // OKLCH tokens matching the chosen compact-bar direction in light (default) and dark (`prefers-color-scheme: dark`).
  const LIGHT = `--i-bg: oklch(100% 0 0); --i-bg-deep: oklch(96.5% 0 0); --i-raised: oklch(100% 0 0);
      --i-hover: oklch(94.5% 0 0); --i-well: oklch(93.5% 0 0); --i-text: oklch(20% 0 0); --i-text-2: oklch(34% 0 0);
      --i-muted: oklch(40% 0 0); --i-border: oklch(13% 0 0 / .16); --i-hairline: oklch(13% 0 0 / .11);
      --i-cap-top: oklch(100% 0 0 / .9); --i-gold-soft: oklch(84% .19 80.46 / .24); --i-gold-ink: oklch(44% .13 76);
      --i-brand: oklch(20% 0 0); --i-act-icon: oklch(20% 0 0); --i-green: oklch(54% .16 148);
      --i-danger: oklch(53% .21 25); --i-danger-soft: oklch(53% .21 25 / .12); --i-focus: oklch(54% 0 0);
      --i-paper: oklch(97.8% 0 0); --i-shadow: 0 3px 8px oklch(13% 0 0 / .10), 0 18px 44px oklch(13% 0 0 / .16);
      --i-cap-shadow: inset 0 1px 0 var(--i-cap-top), 0 1px 2px oklch(13% 0 0 / .14);
      --i-well-shadow: inset 0 1px 3px oklch(13% 0 0 / .12);`;
  const DARK = `--i-bg: oklch(19% 0 0); --i-bg-deep: oklch(14.5% 0 0); --i-raised: oklch(27% 0 0);
      --i-hover: oklch(24% 0 0); --i-well: oklch(13% 0 0); --i-text: oklch(96% 0 0); --i-text-2: oklch(82% 0 0);
      --i-muted: oklch(68% 0 0); --i-border: oklch(100% 0 0 / .13); --i-hairline: oklch(100% 0 0 / .10);
      --i-cap-top: oklch(100% 0 0 / .10); --i-gold-soft: oklch(84% .19 80.46 / .15); --i-gold-ink: oklch(84% .19 80.46);
      --i-brand: oklch(84% .19 80.46); --i-act-icon: oklch(84% .19 80.46); --i-green: oklch(68% .16 148);
      --i-danger: oklch(62% .21 25); --i-danger-soft: oklch(62% .21 25 / .16); --i-focus: oklch(70% 0 0);
      --i-paper: oklch(17% 0 0); --i-shadow: 0 3px 8px oklch(0% 0 0 / .24), 0 18px 44px oklch(0% 0 0 / .32);
      --i-cap-shadow: inset 0 1px 0 var(--i-cap-top), 0 1px 2px oklch(0% 0 0 / .36);
      --i-well-shadow: inset 0 1px 2px oklch(0% 0 0 / .55);`;

  const CSS = `
    :host { all: initial !important; position: fixed !important; inset: 0 !important; z-index: 2147483647 !important;
      pointer-events: none !important; contain: strict !important; display: block !important; }
    * { box-sizing: border-box; }
    .ui { ${LIGHT}
      --i-gold: oklch(84% .19 80.46); --i-gold-hover: oklch(88% .17 82); --i-on-gold: oklch(13% 0 0);
      --i-sans: "Albert Sans", "Avenir Next", "Helvetica Neue", Arial, sans-serif;
      --i-mono: "JetBrains Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
      --i-ease: cubic-bezier(.16, 1, .3, 1);
      font: 400 13px/20px var(--i-sans); color: var(--i-text); -webkit-font-smoothing: antialiased; }
    @media (prefers-color-scheme: dark) { .ui:not([data-bar-theme="light"]) { ${DARK} } }
    .ui[data-bar-theme="dark"] { ${DARK} }
    .ui ::selection { background: var(--i-gold-soft); color: var(--i-text); }
    svg { width: 15px; height: 15px; flex: none; display: block; }
    button:focus-visible, input:focus-visible { outline: 1.5px solid var(--i-focus); outline-offset: 2px; }
    [hidden] { display: none !important; }

    /* Selection, hover, remove & note outline */
    .ring { position: fixed; pointer-events: none; z-index: 90; border: 2px solid var(--i-gold); border-radius: 10px;
      box-shadow: 0 0 0 1px oklch(0% 0 0 / .24), inset 0 0 0 1px oklch(0% 0 0 / .18); transition: opacity .15s var(--i-ease); }
    .ring.hover-only { border-width: 1.5px; opacity: .88; }
    .ring.rm { border-color: var(--i-danger); border-style: dashed; }
    .ring.note-ring { border-color: oklch(70% .12 188); }

    /* Insert placement rail */
    .ins-rail { position: fixed; pointer-events: none; z-index: 92; height: 3px; border-radius: 999px;
      background: var(--i-gold); box-shadow: 0 0 0 1px oklch(0% 0 0 / .25); }
    .ins-rail::before { content: attr(data-label); position: absolute; left: 0; top: -24px; padding: 2px 7px; border-radius: 4px;
      background: var(--i-bg); color: var(--i-gold-ink); border: 1px solid var(--i-border);
      font: 500 11px/16px var(--i-mono); letter-spacing: .06em; text-transform: uppercase; white-space: nowrap; }

    /* Travelling gold light outline while working */
    .run { position: fixed; pointer-events: none; z-index: 91; overflow: visible; }
    .run rect { fill: none; stroke: var(--i-gold); }
    .run .b { stroke-width: 2; opacity: .35; }
    .run .l { stroke-width: 2.5; stroke-linecap: round; stroke-dasharray: 16 84; animation: run 2.2s linear infinite; }
    @keyframes run { to { stroke-dashoffset: -100; } }

    /* Floating hover tag & compare legends */
    .tag, .cmp-l { position: fixed; pointer-events: none; z-index: 93; height: 22px; padding: 0 7px; border-radius: 4px;
      background: var(--i-bg); color: var(--i-text); border: 1px solid var(--i-border);
      box-shadow: 0 2px 6px oklch(0% 0 0 / .18); font: 500 11px/20px var(--i-mono); letter-spacing: .07em;
      text-transform: uppercase; white-space: nowrap; max-width: 40ch; overflow: hidden; text-overflow: ellipsis; }

    /* Tier 1: Global Bottom Capsule */
    .gbar { position: fixed; bottom: 16px; left: 50%; transform: translateX(-50%); z-index: 120; pointer-events: auto;
      display: inline-flex; align-items: center; height: 44px; padding: 4px 6px 4px 12px; gap: 4px;
      max-width: calc(100vw - 16px); background: var(--i-bg); border: 1px solid var(--i-border); border-radius: 12px;
      box-shadow: var(--i-shadow), inset 0 1px 0 var(--i-cap-top); transition: opacity .2s var(--i-ease); }
    .g-brand { position: relative; display: inline-flex; align-items: center; justify-content: center; width: 24px; height: 28px;
      color: var(--i-brand); flex: none; }
    .g-brand svg { width: 17px; height: 17px; }
    .g-dot { position: absolute; right: 0; bottom: 3px; width: 6px; height: 6px; border-radius: 999px;
      background: var(--i-green); box-shadow: 0 0 0 2px var(--i-bg); }
    .g-dot.off { background: var(--i-muted); }
    .g-sep { width: 1px; height: 20px; background: var(--i-hairline); margin: 0 3px; flex: none; }
    .g-modes { display: inline-flex; align-items: center; gap: 2px; }
    .g-mode { appearance: none; border: 0; background: transparent; color: var(--i-muted);
      font: 500 12.5px/20px var(--i-sans); height: 32px; min-width: 32px; padding: 0 8px; border-radius: 8px; cursor: pointer;
      display: inline-flex; align-items: center; justify-content: center; white-space: nowrap; position: relative;
      transition: background .12s var(--i-ease), color .12s var(--i-ease); }
    .g-mode:hover { background: var(--i-hover); color: var(--i-text); }
    .g-mode[aria-pressed="true"] { background: var(--i-raised); color: var(--i-text); box-shadow: var(--i-cap-shadow); padding: 0 11px 0 9px; }
    .g-mode[aria-pressed="true"]::after { content: ""; position: absolute; left: 50%; transform: translateX(-50%); bottom: 2px;
      width: 12px; height: 2px; border-radius: 2px; background: var(--i-gold); }
    .g-mode[data-mode="remove"][aria-pressed="true"]::after { background: var(--i-danger); }
    .g-mode .ml { display: inline-block; max-width: 0; opacity: 0; margin-left: 0; overflow: hidden;
      transition: max-width .22s var(--i-ease), opacity .16s var(--i-ease), margin-left .22s var(--i-ease); }
    .g-mode[aria-pressed="true"] .ml { max-width: 72px; opacity: 1; margin-left: 6px; }
    .eng-strip { display: inline-flex; align-items: center; height: 32px; padding: 3px; gap: 2px; border-radius: 9px;
      background: var(--i-well); box-shadow: var(--i-well-shadow); flex: none; }
    .eng-btn { appearance: none; border: 0; background: transparent; color: var(--i-muted); font: 500 12px/16px var(--i-sans);
      height: 26px; padding: 0 9px; border-radius: 6px; cursor: pointer; display: inline-flex; align-items: center; gap: 5px;
      white-space: nowrap; transition: background .14s var(--i-ease), color .14s var(--i-ease); }
    .eng-btn:hover { color: var(--i-text); }
    .eng-btn[aria-pressed="true"] { background: var(--i-raised); color: var(--i-text); box-shadow: 0 0 0 1px var(--i-border), var(--i-cap-shadow); }
    .eng-led { width: 5px; height: 5px; border-radius: 999px; background: var(--i-muted); opacity: .35; flex: none; }
    .eng-btn[aria-pressed="true"] .eng-led { background: var(--i-gold); opacity: 1; }

    /* Blur pause: opaque surface stays in place, inner controls dimmed, non-interactive */
    .ui.blurred .gbar, .ui.blurred .cbar, .ui.blurred .note, .ui.blurred .chk, .ui.blurred .checks { pointer-events: none; box-shadow: 0 4px 16px oklch(0% 0 0 / .24); }
    .ui.blurred .gbar > *, .ui.blurred .cbar > *, .ui.blurred .note > *, .ui.blurred .chk > *, .ui.blurred .checks > * { opacity: .55; filter: saturate(.25); }
    .ui.blurred .g-dot { background: var(--i-muted); }

    /* Check on the pick: a key on the pick's corner, its misses numbered on their parts, and one list beside the pick. */
    .chk { position: fixed; z-index: 95; pointer-events: auto; height: 22px; padding: 0 7px; border-radius: 4px;
      background: var(--i-bg); color: var(--i-text-2); border: 1px solid var(--i-border);
      box-shadow: 0 2px 6px oklch(0% 0 0 / .18); font: 500 11px/20px var(--i-mono); letter-spacing: .07em;
      text-transform: uppercase; gap: 5px; }
    .chk:hover { color: var(--i-text); background: var(--i-hover); }
    .chk[aria-expanded="true"] { background: var(--i-well); color: var(--i-text); box-shadow: var(--i-well-shadow); }
    .chk[aria-busy="true"] { color: var(--i-muted); }
    .chk b, .num { min-width: 16px; height: 16px; padding: 0 4px; border-radius: 8px; background: var(--i-text); color: var(--i-bg);
      font: 600 10px/16px var(--i-mono); letter-spacing: 0; text-align: center; font-variant-numeric: tabular-nums; display: inline-block; }
    .mk { position: fixed; z-index: 92; pointer-events: none; border: 1.5px dashed var(--i-text); border-radius: 3px; box-shadow: 0 0 0 1px var(--i-bg); }
    .mk.on { border: 2px solid var(--i-text); }
    .mn { position: fixed; z-index: 94; pointer-events: none; box-shadow: 0 0 0 1px var(--i-bg); }
    .checks { position: fixed; z-index: 115; pointer-events: auto; width: min(440px, calc(100vw - 16px)); max-height: calc(100vh - 16px); overflow: auto;
      background: var(--i-bg); border: 1px solid var(--i-border); border-radius: 12px; box-shadow: var(--i-shadow), inset 0 1px 0 var(--i-cap-top); padding: 4px 6px 6px; }
    .lhead { display: flex; align-items: center; gap: 8px; padding: 2px 0 4px 8px; }
    .lhead b { font-weight: 600; }
    .lhead span { flex: 1; min-width: 0; color: var(--i-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .lhead .quiet { height: 28px; min-width: 28px; }
    .row { display: grid; grid-template-columns: 16px minmax(0, 1fr) auto auto; align-items: center; gap: 10px; width: 100%; min-height: 34px;
      padding: 6px 8px; border-radius: 6px; text-align: left; color: var(--i-text); font-weight: 400; cursor: default; }
    button.row:hover, button.row:focus-visible, button.row.on { background: var(--i-hover); }
    .row .m { font: 500 12px/20px var(--i-mono); font-variant-numeric: tabular-nums; }
    .row .d { display: block; color: var(--i-muted); font: 400 11.5px/1.35 var(--i-sans); margin-top: 1px; }
    .row .w, .row.still { color: var(--i-muted); }
    .row.still .m { font-family: var(--i-sans); font-weight: 400; }
    .say { padding: 4px 8px 8px; color: var(--i-text); }
    .foot { display: flex; gap: 8px; justify-content: space-between; padding: 6px 0 0; margin-top: 4px; border-top: 1px solid var(--i-hairline); }

    /* Tier 2: Single-row Contextual Bar (and Notice pill) */
    .pa { position: fixed; z-index: 110; pointer-events: auto; width: max-content; max-width: calc(100vw - 16px); }
    .cbar { background: var(--i-bg); border: 1px solid var(--i-border); border-radius: 12px;
      box-shadow: var(--i-shadow), inset 0 1px 0 var(--i-cap-top); }
    .crow { display: flex; align-items: center; gap: 6px; min-height: 44px; padding: 5px 6px 5px 7px; }
    .c-err { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 10px 4px;
      border-bottom: 1px solid var(--i-hairline); color: var(--i-text); font: 400 12.5px/18px var(--i-sans); white-space: normal; }
    .sel-pill { appearance: none; border: 1px solid var(--i-border); background: var(--i-well); color: var(--i-text);
      height: 30px; padding: 0 9px; border-radius: 7px; cursor: pointer; font: 500 11px/16px var(--i-mono);
      letter-spacing: .06em; text-transform: uppercase; display: inline-grid; place-items: center; flex: none;
      max-width: 160px; overflow: hidden; transition: background .12s var(--i-ease); }
    .sel-pill > span { grid-area: 1 / 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%;
      transition: opacity .12s var(--i-ease); }
    .sel-pill .sp-clear { opacity: 0; color: var(--i-muted); }
    .sel-pill:hover { background: var(--i-raised); }
    .sel-pill:hover .sp-name { opacity: 0; }
    .sel-pill:hover .sp-clear { opacity: 1; color: var(--i-text); }
    .c-inp { width: 248px; min-width: 120px; height: 32px; padding: 0 10px; margin: 0; background: var(--i-well);
      color: var(--i-text); border: 1px solid var(--i-hairline); border-radius: 7px; box-shadow: var(--i-well-shadow);
      font: 400 13.5px/20px var(--i-sans); caret-color: var(--i-gold); outline: none; }
    .c-inp::placeholder { color: var(--i-muted); opacity: 1; }
    .c-inp:focus, .c-inp:focus-visible { outline: none; border-color: var(--i-focus); }
    .ck { appearance: none; border: 0; background: transparent; color: var(--i-text-2); font: 500 12.5px/20px var(--i-sans);
      height: 32px; padding: 0 9px; border-radius: 7px; cursor: pointer; display: inline-flex; align-items: center;
      justify-content: center; gap: 5px; white-space: nowrap; flex: none;
      transition: background .12s var(--i-ease), color .12s var(--i-ease); }
    .ck:hover { background: var(--i-hover); color: var(--i-text); }
    .ck[aria-pressed="true"], .ck[aria-expanded="true"] { background: var(--i-raised); color: var(--i-text); box-shadow: var(--i-cap-shadow); }
    .ck.quiet { color: var(--i-muted); }
    .ck.quiet:hover { color: var(--i-text); }
    .ck.icon { width: 32px; padding: 0; }
    .ck.act-trig { border: 1px solid var(--i-hairline); padding: 0 9px 0 10px; }
    .ck.act-trig.chosen { border-color: var(--i-gold); color: var(--i-text); }
    .ck.act-trig .act-dot { width: 5px; height: 5px; border-radius: 999px; background: var(--i-gold); display: none; }
    .ck.act-trig.chosen .act-dot { display: block; }
    .ck.danger { background: var(--i-danger); color: oklch(98% 0 0); font-weight: 600; padding: 0 12px; }
    .ck.danger:hover { filter: brightness(1.06); }
    .ck.danger[disabled] { opacity: .5; cursor: default; filter: none; }
    .ck.gold { background: var(--i-gold); color: var(--i-on-gold); font-weight: 600; padding: 0 13px; }
    .ck.gold.icon { width: 32px; padding: 0; }
    .ck.gold:hover { background: var(--i-gold-hover); color: var(--i-on-gold); }
    .ck.gold[disabled] { background: var(--i-well); color: var(--i-muted); cursor: default; }

    /* Segmented version strip & insert placement strip */
    .vstrip { display: inline-flex; align-items: center; height: 32px; padding: 3px; gap: 2px; border-radius: 8px;
      background: var(--i-well); box-shadow: var(--i-well-shadow); }
    .vstrip button { appearance: none; border: 0; background: transparent; color: var(--i-muted);
      font: 500 12px/16px var(--i-mono); font-variant-numeric: tabular-nums; height: 26px; min-width: 28px;
      padding: 0 9px; border-radius: 6px; cursor: pointer; position: relative;
      transition: color .12s var(--i-ease), background .12s var(--i-ease); }
    .vstrip button:hover { color: var(--i-text); }
    .vstrip button[aria-pressed="true"] { background: var(--i-raised); color: var(--i-text); box-shadow: var(--i-cap-shadow); }
    .vstrip button[aria-pressed="true"]::after { content: ""; position: absolute; left: 50%; transform: translateX(-50%);
      bottom: 2px; width: 12px; height: 2px; border-radius: 2px; background: var(--i-gold); }
    .vstrip.text-keys button { font-family: var(--i-sans); font-size: 12px; }

    /* Working progress dots & inline labels */
    .dots { display: inline-flex; align-items: center; gap: 5px; padding: 0 4px; }
    .dots i { width: 6px; height: 6px; border-radius: 999px; background: var(--i-muted); opacity: .35; font-style: normal; }
    .dots i.done { background: var(--i-gold); opacity: 1; }
    .dots i.now { background: var(--i-gold); opacity: 1; animation: dotPulse 1.1s ease-in-out infinite; }
    @keyframes dotPulse { 0%, 100% { transform: scale(.85); opacity: .5; } 50% { transform: scale(1.15); opacity: 1; } }
    .c-meta { color: var(--i-muted); font-size: 12.5px; padding: 0 4px; white-space: nowrap; }
    .c-strong { color: var(--i-text); font-weight: 600; padding: 0 4px 0 6px; white-space: nowrap; }
    .c-check { color: var(--i-gold-ink); display: inline-flex; padding-left: 6px; }

    /* Compact 3x3 sub-command popover */
    .act-pop { position: fixed; z-index: 130; pointer-events: auto; width: 316px; max-width: calc(100vw - 16px); padding: 6px;
      background: var(--i-bg); border: 1px solid var(--i-border); border-radius: 10px;
      box-shadow: var(--i-shadow), inset 0 1px 0 var(--i-cap-top); }
    .act-head { display: flex; align-items: center; justify-content: space-between; padding: 2px 6px 6px; }
    .act-head span { font: 500 11px/16px var(--i-mono); letter-spacing: .08em; text-transform: uppercase; color: var(--i-muted); }
    .act-head button { appearance: none; border: 0; background: transparent; color: var(--i-muted);
      font: 500 11.5px/16px var(--i-sans); cursor: pointer; padding: 2px 5px; border-radius: 4px; }
    .act-head button:hover { color: var(--i-text); background: var(--i-hover); }
    .act-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 3px; }
    .act-item { appearance: none; border: 0; background: transparent; color: var(--i-text-2);
      font: 500 12px/16px var(--i-sans); padding: 7px 8px; border-radius: 7px; cursor: pointer;
      display: flex; align-items: center; gap: 7px; text-align: left;
      transition: background .1s var(--i-ease), color .1s var(--i-ease); }
    .act-item:hover { background: var(--i-hover); color: var(--i-text); }
    .act-item[aria-checked="true"] { background: var(--i-gold-soft); color: var(--i-text); }
    .act-item[aria-checked="true"] svg { color: var(--i-act-icon); }

    /* Notice pill */
    .note { display: flex; align-items: center; gap: 8px; padding: 6px 8px 6px 12px; background: var(--i-bg);
      border: 1px solid var(--i-border); border-radius: 12px; box-shadow: var(--i-shadow); white-space: normal; }
    .note .txt { flex: 0 1 auto; min-width: 0; color: var(--i-text); }
    .acts { display: inline-flex; flex: none; gap: 6px; align-items: center; }
    .cmd { padding: 0 10px; border-radius: 7px; background: var(--i-well); box-shadow: var(--i-well-shadow); color: var(--i-text);
      font: 400 12px/32px var(--i-mono); white-space: nowrap; user-select: all; }
    .key { height: 32px; padding: 0 12px; border-radius: 7px; background: var(--i-raised); color: var(--i-text);
      border: 1px solid var(--i-border); box-shadow: var(--i-cap-shadow); }

    /* Compare wipe */
    .was { position: fixed; background-repeat: no-repeat; background-color: var(--i-paper); }
    .cmp-h { position: fixed; width: 0; cursor: ew-resize; pointer-events: auto; touch-action: none; }
    .cmp-h::before { content: ""; position: absolute; top: 0; bottom: 0; left: -1px; width: 2px; background: var(--i-text);
      box-shadow: 0 0 0 1px var(--i-bg); }
    .cmp-h::after { content: ""; position: absolute; top: 0; bottom: 0; left: -14px; width: 28px; }
    .grip { position: absolute; top: 50%; left: 0; transform: translate(-50%, -50%); width: 34px; height: 34px; border-radius: 50%;
      background: var(--i-bg); color: var(--i-text); border: 1px solid var(--i-border); display: grid; place-items: center;
      box-shadow: var(--i-shadow); z-index: 1; }

    @media (max-width: 640px) {
      .gbar { bottom: 10px; height: auto; padding: 4px 5px 4px 7px; gap: 2px; }
      .g-sep { margin: 0 1px; }
      .g-mode { height: 34px; min-width: 30px; padding: 0 5px; }
      .g-mode[aria-pressed="true"] { padding: 0 8px 0 6px; }
      .eng-btn { padding: 0 6px; font-size: 11px; }
      .gbar .ck.icon { width: 30px; height: 32px; }
      .crow { flex-wrap: wrap; padding: 6px; gap: 6px; }
      .crow [data-a="go"], .crow [data-a="keep"] { margin-left: auto; }
      .c-inp { width: 100%; order: 1; flex: 1 0 100%; font-size: 16px; height: 38px; }
      .ck { height: 36px; }
      .act-pop { width: calc(100vw - 20px); }
      .act-grid { grid-template-columns: repeat(2, 1fr); }
      .note { flex-wrap: wrap; }
      .note .txt { flex: 1 1 0; padding: 4px 0; }
      .note .quiet { order: 1; }
      .note .acts { order: 2; flex: 1 0 100%; justify-content: flex-end; }
    }
    @media (max-width: 480px) {
      .cbar .label { display: none; }
      .vstrip { flex: 1 1 auto; }
      .vstrip button { flex: 1 1 auto; padding: 0 6px; }
    }
    @media (pointer: coarse) { .ck, .g-mode { min-width: 40px; min-height: 40px; } .c-inp { height: 42px; } }
    @media (prefers-reduced-motion: reduce) {
      *, *::before, *::after { animation: none !important; transition: none !important; }
      .run .l { stroke-dasharray: none; opacity: .85; }
    }`;

  let host = null, $ = null, port = null, loop = 0, schemeMql = null;
  const onScheme = () => { if (host && !S.theme) draw(); };
  /**
   * mode: off, notice, browsing (site stays interactive; bottom capsule ready), picking (hover outlines, click picks),
   * asking (single-row contextual bar), working (travelling gold light), ready (versions + compare + keep), kept.
   */
  const S = {
    mode: 'off', tool: 'browse', hover: null, el: null, pick: null, action: null, actionsOpen: false, ask: '',
    versions: [], cur: 0, cmp: false, cx: 0.5, streaming: false, line: '', keptMsg: '', keepRefused: false,
    snap: null, fresh: 0, draw: 0, sight: false, pickOverflowX: 0, notice: null, copied: false, theme: null, chk: null, hot: 0,
  };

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
  const shownRoot = () => document.querySelector('[data-live-variant] > .v-root') ?? S.el;
  const currentTool = () => (LP ? LP.mode : S.tool);
  const pausedLoop = () => Boolean(LP && !LP.active);
  const systemDark = () => typeof matchMedia === 'function' && matchMedia('(prefers-color-scheme: dark)').matches;
  const effectiveTheme = () => S.theme ?? (systemDark() ? 'dark' : 'light');

  /* --------------------------------- the port --------------------------------- */

  function send(message) {
    if (!port) {
      port = (L.connect ?? (() => chrome.runtime.connect({ name: 'live' })))();
      port.onMessage.addListener(heard);
      port.onDisconnect.addListener(() => {
        port = null;
        clearVoiceWaiters();
        if (S.mode === 'working' || S.streaming) { S.streaming = false; fail('failed'); }
      });
    }
    port.postMessage(message);
  }

  let snapped = null, snapInFlight = false, snapSeq = 0;
  let voiceSeq = 0;
  const VOICE_TIMEOUT_MS = 5000;
  const voiceWaiters = new Map();
  function clearVoiceWaiters() {
    for (const finish of voiceWaiters.values()) finish({ ref: null, confidence: 0 });
    voiceWaiters.clear();
  }
  function parseDataImage(url) {
    const m = typeof url === 'string' && /^data:(image\/(?:png|jpeg|webp));base64,([A-Za-z0-9+/]+={0,2})$/.exec(url);
    return m && m[2].length <= 350_000 ? { mediaType: m[1], dataBase64: m[2] } : null;
  }
  function dropVariant(variantIndex) {
    const pos = S.versions.findIndex((item) => item.index === variantIndex);
    if (pos < 0) return;
    S.versions.splice(pos, 1);
    if (S.cur > pos + 1) S.cur -= 1;
    else if (S.cur === pos + 1) S.cur = Math.min(S.cur, S.versions.length);
    if (!S.versions.length && S.streaming && S.mode === 'ready') S.mode = 'working';
    showCurrent();
    if (!S.versions.length && !S.streaming && (S.mode === 'ready' || S.mode === 'working')) { fail('failed'); return; }
    settle();
  }
  function heard(message) {
    if ('snap' in message) { snapped?.(message.snap, message.snapId); return; }
    if (message.voiceElement) {
      const resolve = voiceWaiters.get(message.voiceElement.id);
      if (resolve) { voiceWaiters.delete(message.voiceElement.id); resolve(message.voiceElement); }
      return;
    }
    if (message.variantCheck) {
      if (message.variantCheck.draw === S.draw && message.variantCheck.drop === true) dropVariant(message.variantCheck.index);
      return;
    }
    if (message.draw !== S.draw) return;
    if (typeof message.pick === 'string') { S.sight = message.sight === true; return; }
    if (message.variant) check(message.variant);
    else if (message.failed) { S.streaming = false; if (S.versions.length) settle(); else fail(message.failed); }
    else if (message.done) { S.streaming = false; settle(); }
  }

  /* ------------------------------ drawing versions ------------------------------ */

  const inserting = () => (LP?.mode === 'insert' ? LP.place ?? 'after' : undefined);

  function showCurrent() {
    const v = S.versions[S.cur - 1];
    if (v) {
      showView(S.el, v, `live-${v.index}`, S.pick.urls, inserting());
      maybeVisualCheck(v);
    } else {
      restoreView();
    }
  }

  const SECRET_AC = /(?:^|\s)(?:current-password|new-password|one-time-code|cc-\S*)(?=\s|$)/i;
  const normTokens = (s) => String(s ?? '').replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2').replace(/([a-z0-9])([A-Z])/g, '$1 $2').replace(/[_-]+/g, ' ');
  const SECRET_NAME = /passw|pwd|card\s*(?:num|no|number|holder|exp)|credit\s*card|debit\s*card|\bcc\s*(?:num|no|number|exp|csc|cvc|cvv)\b|\b(?:cvv|cvc|csc|otp|totp|2fa|mfa|pin|ssn|iban)\b|social\s*sec|security\s*code|passcode|verif(?:y|ication)\s*code|auth\s*code|one\s*time|\btoken\b|\bsecret\b|api\s*key|private\s*key|credential|routing\s*num|account\s*num/i;
  const matchesSecretName = (s) => SECRET_NAME.test(normTokens(s));
  const PLAIN_TYPE = /^(?:checkbox|radio|button|submit|hidden|file|range|color|image|reset|date|datetime-local|month|time|week)$/i;
  const isOpaqueFrame = (el) => el.localName === 'iframe' || el.localName === 'object' || el.localName === 'embed';
  function readShadow(el) {
    if (!el || el === host) return { root: null, unreadable: false };
    const api = globalThis.chrome?.dom?.openOrClosedShadowRoot;
    if (typeof api === 'function') {
      try { return { root: api(el) ?? null, unreadable: false }; }
      catch { return { root: el.shadowRoot ?? null, unreadable: !el.shadowRoot }; }
    }
    return { root: el.shadowRoot ?? null, unreadable: Boolean(el.localName.includes('-') && !el.shadowRoot) };
  }
  const shadowOf = (el) => readShadow(el).root;
  const hasUnreadableShadow = (el) => readShadow(el).unreadable;
  function* walkTree(root) {
    if (!root || root === host) return;
    const stack = [root];
    while (stack.length) {
      const node = stack.pop();
      if (!node || node === host) continue;
      if (node.nodeType === 1) yield node;
      const sr = node.nodeType === 1 ? shadowOf(node) : null;
      if (sr) {
        for (let i = sr.children.length - 1; i >= 0; i--) stack.push(sr.children[i]);
      }
      const kids = node.children;
      if (kids) {
        for (let i = kids.length - 1; i >= 0; i--) stack.push(kids[i]);
      }
    }
  }
  const parentComposed = (el) => el?.parentElement ?? (el?.getRootNode?.()?.host ?? null);
  const isNumericCodeInput = (el, type) => {
    if (el.localName !== 'input' || PLAIN_TYPE.test(type)) return false;
    const mode = (el.getAttribute('inputmode') ?? '').toLowerCase();
    const max = Number(el.getAttribute('maxlength'));
    if (mode === 'numeric' || mode === 'decimal' || type === 'tel') return !(Number.isInteger(max) && max > 24);
    if (type === 'number') return !el.hasAttribute('maxlength') || (Number.isInteger(max) && max >= 1 && max <= 8);
    return false;
  };
  const labelMatchesSecret = (el) => Boolean(el.labels?.length && [...el.labels].some((l) => matchesSecretName(l.textContent ?? '')));
  const isSecretEl = (el) => {
    if (!el || el.nodeType !== 1 || el === host) return false;
    if (O()?.isSecret?.(el)) return true;
    const type = (el.getAttribute('type') ?? '').toLowerCase();
    return (el.localName === 'input' && type === 'password')
      || el.hasAttribute('data-impeccable-secret-field') || el.hasAttribute('data-impeccable-secret-maybe')
      || SECRET_AC.test(el.getAttribute('autocomplete') ?? '')
      || isNumericCodeInput(el, type)
      || ((el.localName === 'input' || el.localName === 'textarea') && !PLAIN_TYPE.test(type)
        && (['name', 'id', 'placeholder', 'aria-label', 'title'].some((a) => matchesSecretName(el.getAttribute(a) ?? '')) || labelMatchesSecret(el)));
  };
  const isSensitiveNode = (el) => isSecretEl(el) || isOpaqueFrame(el) || hasUnreadableShadow(el);
  function hasSecretDescendant(el) {
    if (!el) return false;
    let first = true;
    for (const node of walkTree(el)) {
      if (first) { first = false; if (hasUnreadableShadow(node)) return true; continue; }
      if (isSensitiveNode(node)) return true;
    }
    return false;
  }
  function overlapsSecret(rect) {
    if (!rect || !(rect.width > 0) || !(rect.height > 0)) return false;
    const stack = [[document.documentElement, false]];
    while (stack.length) {
      const [node, parentSensitive] = stack.pop();
      if (!node || node === host) continue;
      const sensitive = parentSensitive || (node.nodeType === 1 && isSensitiveNode(node));
      if (sensitive && node.nodeType === 1 && overlaps(rect, node.getBoundingClientRect())) return true;
      const sr = node.nodeType === 1 ? shadowOf(node) : null;
      if (sr) {
        for (let i = sr.children.length - 1; i >= 0; i--) stack.push([sr.children[i], sensitive]);
      }
      const kids = node.children;
      if (kids) {
        for (let i = kids.length - 1; i >= 0; i--) stack.push([kids[i], sensitive]);
      }
    }
    return false;
  }
  function frameSignature(rect, target) {
    let nodes = 0, shadows = 0;
    const boxes = [];
    for (const el of walkTree(document.documentElement)) {
      nodes++;
      if (shadowOf(el)) shadows++;
      if (target && (el === target || target.contains(el))) continue;
      const b = el.getBoundingClientRect();
      if (!overlaps(rect, b)) continue;
      const cs = getComputedStyle(el);
      boxes.push(`${el.localName}:${b.left},${b.top},${b.width},${b.height}:${cs.display}:${cs.visibility}:${cs.opacity}:${cs.transform}:${cs.zIndex}`);
    }
    return `${nodes}|${shadows}|${boxes.join(';')}`;
  }

  function maybeVisualCheck(v) {
    if (!S.sight || !v || v.sightChecked || v.sightInFlight || snapInFlight || S.mode !== 'ready') return;
    if (inSecret() || hasSecretDescendant(S.el) || S.snap?.secretOverlap || S.snap?.mutated) return;
    const atDraw = S.draw;
    const idx = v.index;
    const action = S.action || 'freeform';
    const label = S.pick?.label;
    const origSnap = S.snap;
    v.sightInFlight = true;
    void Promise.resolve().then(async () => {
      try {
        if (!S.sight || S.draw !== atDraw || S.versions[S.cur - 1]?.index !== idx || snapInFlight) return;
        const target = shownRoot();
        if (!target || overlapsSecret(target.getBoundingClientRect())) return;
        const snapViewGen = viewGen;
        const variantSnap = await takeSnap({ target, allowVariant: true });
        if (!S.sight || S.draw !== atDraw || viewGen !== snapViewGen || S.versions[S.cur - 1]?.index !== idx
          || !variantSnap || variantSnap.secretOverlap || variantSnap.moved || variantSnap.mutated) return;
        const [variantImage, originalImage] = await Promise.all([
          cropSnap(variantSnap),
          origSnap && !origSnap.secretOverlap && !origSnap.moved && !origSnap.mutated ? cropSnap(origSnap) : Promise.resolve(null),
        ]);
        if (!S.sight || S.draw !== atDraw || viewGen !== snapViewGen || S.versions[S.cur - 1]?.index !== idx || !variantImage) return;
        v.sightChecked = true;
        send({
          checkVariant: {
            draw: atDraw,
            index: idx,
            action,
            ...(label ? { elementLabel: label } : {}),
            ...(v.geom ? { geometry: v.geom } : {}),
            variantImage,
            ...(originalImage ? { originalImage } : {}),
          },
        });
      } finally {
        v.sightInFlight = false;
      }
    });
  }

  function check(raw) {
    if (S.mode !== 'working' && S.mode !== 'ready') return;
    let v;
    let geom = null;
    try {
      const applied = raw.edits ? L.edits.apply(S.pick.html, raw.edits) : null;
      v = { index: raw.index, css: raw.css ?? '', html: applied ? applied.html : raw.html, raw };
      const wrapper = showView(S.el, v, `live-${v.index}`, S.pick.urls, inserting());
      if (typeof L.render.measure === 'function' && typeof L.render.checkGeometry === 'function') {
        geom = L.render.measure(wrapper, {
          originalOverflowX: S.pickOverflowX,
          hasCssChange: Boolean((raw.css ?? '').trim()),
          ...(applied ? { matchedEdits: applied.applied } : {}),
        });
        if (L.render.checkGeometry(geom)) v = null;
      }
    } catch {
      v = null;
    }
    showCurrent();
    if (v) {
      v.geom = geom;
      S.versions.push(v);
      S.fresh = S.versions.length;
      if (S.mode === 'working') { S.mode = 'ready'; S.cur = 1; showCurrent(); }
    }
    settle();
  }

  function settle() {
    if (!S.streaming && !S.versions.length && (S.mode === 'working' || S.mode === 'ready')) { fail('failed'); return; }
    draw();
  }

  function fail(why) {
    if (port) send({ stop: true });
    S.draw++; S.streaming = false; S.sight = false;
    restoreView();
    S.versions = []; S.cur = 0; S.cmp = false;
    S.line = lineFor(why);
    set('asking');
  }

  function overlaps(boxA, boxB) {
    return boxA.width > 0 && boxA.height > 0 && boxA.bottom > boxB.top && boxA.top < boxB.bottom && boxA.right > boxB.left && boxA.left < boxB.right;
  }

  /** Crops a tab snapshot strictly to the element's own bounding box so nothing outside the pick leaves the page. */
  async function cropSnap(snap) {
    if (!snap?.url || !(snap.w > 0) || !(snap.h > 0) || !(snap.vw > 0) || !(snap.vh > 0)) return null;
    try {
      const img = await new Promise((resolve, reject) => {
        const i = new Image();
        i.onload = () => resolve(i);
        i.onerror = reject;
        i.src = snap.url;
      });
      const sx = (snap.x / snap.vw) * img.naturalWidth;
      const sy = (snap.y / snap.vh) * img.naturalHeight;
      const sw = (snap.w / snap.vw) * img.naturalWidth;
      const sh = (snap.h / snap.vh) * img.naturalHeight;
      if (!(sw > 0) || !(sh > 0)) return null;
      const scale = Math.min(1, 640 / Math.max(sw, sh));
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(sw * scale));
      canvas.height = Math.max(1, Math.round(sh * scale));
      canvas.getContext('2d')?.drawImage(img, sx, sy, sw, sh, 0, 0, canvas.width, canvas.height);
      return parseDataImage(canvas.toDataURL('image/jpeg', 0.8));
    } catch {
      return null;
    }
  }

  /** The element's pixels (before any variant shows by default, or the shown variant when `allowVariant` is set). */
  async function takeSnap({ target = S.el, allowVariant = false } = {}) {
    const el = S.el;
    if (!el || !target || !host || !$) return null;
    const r = target.getBoundingClientRect();
    const sx0 = scrollX, sy0 = scrollY, vw0 = innerWidth, vh0 = innerHeight;
    const isZoomed = () => {
      const vv = globalThis.visualViewport;
      return Boolean(vv && (vv.scale !== 1 || vv.offsetLeft !== 0 || vv.offsetTop !== 0));
    };
    const zoomedBefore = isZoomed();
    const secretBefore = overlapsSecret(r);
    const sigBefore = frameSignature(r, target);
    const covers = (!$.pa.hidden && overlaps($.pa.getBoundingClientRect(), r))
      || (!$.gbar.hidden && overlaps($.gbar.getBoundingClientRect(), r))
      || (!$.actPop.hidden && overlaps($.actPop.getBoundingClientRect(), r))
      || (!$.list.hidden && overlaps($.list.getBoundingClientRect(), r));
    snapInFlight = true;
    const snapId = ++snapSeq;
    let url = null;
    let mutated = false;
    const observers = [];
    const obsOpts = { childList: true, subtree: true, attributes: true, characterData: true };
    const watch = (root) => {
      if (!root || typeof MutationObserver !== 'function') return;
      const obs = new MutationObserver((records) => {
        if (records.some((m) => m.target !== host && !host?.contains?.(m.target))) mutated = true;
      });
      obs.observe(root, obsOpts);
      observers.push(obs);
    };
    try {
      if (covers) host.style.setProperty('visibility', 'hidden', 'important');
      $.tag.style.visibility = $.run.style.visibility = $.ring.style.visibility = $.insRail.style.visibility = $.chk.style.visibility = $.marks.style.visibility = 'hidden';
      watch(document.documentElement);
      for (const node of walkTree(document.documentElement)) {
        const sr = shadowOf(node);
        if (sr) watch(sr);
      }
      await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
      url = await new Promise((done) => {
        snapped = (gotUrl, gotId) => {
          if (gotId !== snapId) return;
          done(gotUrl);
        };
        try { send({ snap: { id: snapId } }); } catch { done(null); return; }
        setTimeout(() => done(null), 1500);
      });
    } finally {
      for (const obs of observers) obs.disconnect();
      snapped = null;
      snapInFlight = false;
      if (host && $) {
        host.style.removeProperty('visibility');
        $.tag.style.visibility = $.run.style.visibility = $.ring.style.visibility = $.insRail.style.visibility = $.chk.style.visibility = $.marks.style.visibility = '';
      }
      void Promise.resolve().then(() => {
        const cur = S.versions[S.cur - 1];
        if (S.mode === 'ready' && cur) maybeVisualCheck(cur);
      });
    }
    if (!host || !url || S.el !== el || (!allowVariant && document.querySelector('[data-live-variant]'))) return null;
    const rNow = target.isConnected ? target.getBoundingClientRect() : null;
    const moved = !rNow || zoomedBefore || isZoomed() || scrollX !== sx0 || scrollY !== sy0 || innerWidth !== vw0 || innerHeight !== vh0
      || document.visibilityState === 'hidden'
      || rNow.left !== r.left || rNow.top !== r.top || rNow.width !== r.width || rNow.height !== r.height;
    const vis = { left: Math.max(0, r.left), top: Math.max(0, r.top), right: Math.min(innerWidth, r.right), bottom: Math.min(innerHeight, r.bottom) };
    if (vis.right <= vis.left || vis.bottom <= vis.top) return null;
    const visBox = { left: vis.left, top: vis.top, right: vis.right, bottom: vis.bottom, width: vis.right - vis.left, height: vis.bottom - vis.top };
    const secretOverlap = secretBefore || overlapsSecret(visBox);
    const frameChanged = mutated || frameSignature(r, target) !== sigBefore;
    return { url, vw: innerWidth, vh: innerHeight, dx: vis.left - r.left, dy: vis.top - r.top, x: vis.left, y: vis.top, w: vis.right - vis.left, h: vis.bottom - vis.top, secretOverlap, moved, mutated: frameChanged };
  }

  async function go(action, said) {
    const ask = said ?? $.pa.querySelector('.c-inp')?.value.trim() ?? S.ask.trim();
    const act = action && ACTION_IDS.has(action) ? action : null;
    if (!act && !ask) return;
    S.action = act; S.ask = ask; S.actionsOpen = false; S.line = ''; S.keepRefused = false;
    S.versions = []; S.cur = 0; S.cmp = false; S.streaming = true;
    restoreView();
    S.sight = false;
    set('working');
    const draw = ++S.draw;
    S.snap = await takeSnap();
    if (S.draw !== draw || S.mode !== 'working') return;
    const { label, url, html, css } = S.pick;
    send({ draw: { id: draw, action: act, ask, pick: { label, url, html, css } } });
  }

  function stop() {
    if (LP) dropDraw();
    if (port || !LP) send({ stop: true });
    S.draw++; S.streaming = false; S.sight = false;
    restoreView();
    S.versions = []; S.cur = 0; S.cmp = false;
  }

  /* ------------------------------ the person's moves ------------------------------ */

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

  function setTool(tool) {
    if (S.mode === 'working' || S.mode === 'ready' || S.versions.length) stop();
    restoreView();
    const next = currentTool() === tool && (S.mode === 'picking' || S.mode === 'browsing') ? 'browse' : tool;
    S.actionsOpen = false; S.el = null; S.pick = null; S.hover = null; S.action = null; S.ask = '';
    S.line = ''; S.keptMsg = ''; S.keepRefused = false; S.snap = null;
    if (LP) {
      selGen++;
      LP.mode = next; LP.place = null; LP.removing = false; LP.offered = false; LP.drewWith = null;
    } else {
      S.tool = next === 'pick' ? 'pick' : 'browse';
    }
    set(next === 'browse' ? 'browsing' : 'picking');
  }

  function take(el, at) {
    if (S.mode === 'working' || S.mode === 'ready' || S.versions.length) stop();
    restoreView();
    selGen++;
    if (LP) {
      LP.removing = false; LP.drewWith = null;
      if (LP.offered) { LP.mode = 'pick'; LP.offered = false; }
      LP.place = LP.mode === 'insert' ? placeOf(el, at) : null;
    }
    S.el = el;
    S.pickOverflowX = Math.max(0, (el.scrollWidth ?? 0) - (el.clientWidth ?? 0));
    S.pick = L.capture.capture(el);
    S.action = null; S.actionsOpen = false; S.ask = ''; S.hover = null;
    S.line = ''; S.keptMsg = ''; S.keepRefused = false; S.snap = null;
    if (LP) pinPick(S.pick);
    // With Loop, Check runs by itself once the pick settles (a quick run of picks checks only the last).
    S.chk = null;
    clearTimeout(checkTimer);
    if (loopOwned()) checkTimer = setTimeout(checkNow, CHECK_SOON_MS);
    set('asking');
  }

  function pinPick(at) {
    const out = O().element(at.html, at.css, { secret: inSecret(), hidden: secretNames() });
    at.out = { html: out.html, css: out.css };
    at.hash = O().hash(at.out, Boolean(LP?.hashV2));
  }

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
    const inp = $.pa?.querySelector('.c-inp');
    if (inp) inp.focus({ preventScroll: true });
  }

  function submitAsk() {
    if (!S.el || !S.pick || S.mode !== 'asking') return;
    const ask = ($.pa?.querySelector('.c-inp')?.value ?? S.ask).trim();
    S.ask = ask;
    S.actionsOpen = false;
    if (loopOwned() && LP.engine === 'designer') {
      loopDraw(ask || null, S.action);
      return;
    }
    if (!S.action && !ask) {
      if (currentTool() === 'pick') { S.actionsOpen = true; renderActionPop(); }
      else $.pa?.querySelector('.c-inp')?.focus({ preventScroll: true });
      return;
    }
    if (LP) LP.drewWith = 'instant';
    void go(S.action, ask);
  }

  function flip(by) {
    const n = S.versions.length + 1;
    S.cur = (S.cur + by + n) % n;
    S.line = ''; S.keepRefused = false;
    if (!S.cur) S.cmp = false;
    S.fresh = 0;
    showCurrent();
    draw();
  }

  function instruction(v) {
    const { selector, label } = S.pick;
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

  function copy(text) {
    if (typeof navigator.clipboard?.writeText !== 'function') return Promise.resolve('insecure');
    return navigator.clipboard.writeText(text).then(() => 'copied', () => 'failed');
  }

  async function copyCurrent() {
    const v = S.versions[S.cur - 1];
    if (!v) return;
    send({ stop: true });
    S.draw++; S.streaming = false; S.line = ''; S.cmp = false; S.keepRefused = false;
    const copied = copy(instruction(v));
    restoreView();
    const how = await copied;
    if (how === 'copied') { S.versions = []; S.cur = 0; S.keptMsg = 'Copied for your coding agent'; set('kept'); return; }
    S.line = how === 'insecure' ? LINES.insecure : LINES.copy;
    showCurrent();
    set('ready');
  }

  async function keep() {
    const v = S.versions[S.cur - 1];
    if (!v || S.mode !== 'ready') return;
    if (loopOwned()) {
      const vid = ids()[S.cur - 1];
      if (!vid) return;
      const atGen = selGen, atDraw = S.draw;
      const markRefused = () => {
        if (selGen !== atGen || S.draw !== atDraw || S.mode !== 'ready') return;
        S.line = 'Your agent didn’t take it'; S.keepRefused = true; draw();
      };
      if (LP.drewWith === 'instant') {
        if (!S.pick?.hash) return;
        const was = pinnedNow();
        if (!was) return;
        const kept = L.sanitize.source({ html: v.html, css: v.css }, S.pick.html, S.pick.urls);
        const out = O().element(kept.html, kept.css ?? '', { secret: inSecret(), hidden: secretNames() });
        const name = inSecret() ? S.el.localName : S.pick.label;
        S.line = 'Sent to your agent'; S.keepRefused = false;
        draw();
        chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, keep: { op: 'apply', variantId: vid, selGen, hash: S.pick.hash, element: { name, html: out.html, css: out.css }, original: { name, html: was.html, css: was.css } } } })
          .then((r) => { if (r && r.ok === false) markRefused(); }, markRefused);
        return;
      }
      if (!LP.drawId) return;
      S.line = 'Sent to your agent'; S.keepRefused = false;
      draw();
      chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, keep: { drawId: LP.drawId, variantId: vid, selGen } } })
        .then((r) => { if (r && r.ok === false) markRefused(); }, markRefused);
      return;
    }
    if (startedByLoop) return;
    await copyCurrent();
  }

  function confirmRemove() {
    if (!loopOwned() || LP.mode !== 'remove' || !S.el || !S.pick?.hash || LP.removing) return;
    const out = pinnedNow();
    if (!out) return;
    LP.removing = selGen;
    const name = inSecret() ? S.el.localName : S.pick.label;
    draw();
    chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, keep: { op: 'remove', selGen, hash: S.pick.hash, element: { name, html: out.html, css: out.css } } } })
      .then((r) => { if (r && r.ok === false && LP?.removing === selGen) { LP.removing = false; S.line = 'Your agent didn’t take it'; draw(); } }, () => { if (LP?.removing === selGen) { LP.removing = false; S.line = 'Your agent didn’t take it'; draw(); } });
  }

  function discard() {
    stop();
    S.line = ''; S.keepRefused = false;
    set('asking');
  }

  function offerRemove() {
    if (!loopOwned() || LP.mode !== 'pick' || !S.el || !S.pick || LP.removing) return false;
    if (S.mode === 'working' || S.mode === 'ready' || S.versions.length) stop();
    LP.mode = 'remove'; LP.place = null; LP.offered = true;
    S.actionsOpen = false; S.line = '';
    set('asking');
    return true;
  }

  /** Esc: one step back each time (popover -> working/versions -> ask/kept -> picking -> browse -> passes through). */
  function back() {
    if (S.actionsOpen) { S.actionsOpen = false; renderActionPop(); draw(); return; }
    if (LP?.offered && LP.mode === 'remove' && S.el && !LP.removing) { LP.mode = 'pick'; LP.offered = false; draw(); }
    else if (S.mode === 'working' || S.mode === 'ready') discard();
    else if (S.mode === 'asking' || S.mode === 'kept') {
      if (S.versions.length) stop();
      restoreView();
      S.versions = []; S.cur = 0; S.cmp = false;
      S.el = null; S.pick = null; S.line = ''; S.keptMsg = ''; S.keepRefused = false; S.action = null; S.ask = '';
      if (LP) { LP.place = null; LP.removing = false; LP.offered = false; selGen++; }
      set(currentTool() === 'browse' ? 'browsing' : 'picking');
    } else if (loopOwned()) {
      if (LP.mode !== 'browse') {
        LP.mode = 'browse'; LP.place = null; LP.removing = false; LP.offered = false;
        S.hover = null; S.line = '';
        set('browsing');
      }
    } else if (S.tool !== 'browse') {
      S.tool = 'browse'; S.hover = null; S.line = '';
      set('browsing');
    } else close();
  }

  /* ------------------------------ page listeners ------------------------------ */

  const picking = () => (!startedByLoop || loopOwned()) && currentTool() !== 'browse' && (S.mode === 'picking' || S.mode === 'kept');

  function onMove(e) {
    if (!e.isTrusted) return;
    S.point = [e.clientX, e.clientY];
    if (!picking()) { if (S.hover) { S.hover = null; draw(); } return; }
    const el = ours(e) ? null : e.target;
    if (el !== S.hover) { S.hover = pickable(el) ? el : null; draw(); }
  }

  function onPress(e) {
    if (!e.isTrusted || !picking() || ours(e) || !pickable(e.target)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.type === 'click') pick(e.target, { x: e.clientX, y: e.clientY });
  }

  function onDocClick(e) {
    if (!e.isTrusted || !S.actionsOpen || ours(e)) return;
    S.actionsOpen = false;
    renderActionPop();
    draw();
  }

  function onKey(e) {
    if (!e.isTrusted || S.mode === 'off' || S.mode === 'notice' || pausedLoop()) return;
    const inner = e.target === host ? $.root.activeElement : e.composedPath()[0];
    const sealed = inner !== host && inner instanceof Element && inner.localName.includes('-') && !inner.shadowRoot && inner.getRootNode().activeElement === inner;
    const field = sealed || (inner instanceof Element && (inner.matches('input, textarea, select') || inner.isContentEditable));
    // In Browse mode, Escape passes straight through to the host page untouched.
    if (S.mode === 'browsing') {
      if (field || e.metaKey || e.ctrlKey || e.altKey) return;
      if (e.key === 'p' || e.key === 'P') { e.preventDefault(); e.stopImmediatePropagation(); setTool('pick'); }
      else if ((e.key === 'i' || e.key === 'I') && loopOwned()) { e.preventDefault(); e.stopImmediatePropagation(); setTool('insert'); }
      return;
    }
    let handled = true;
    if (e.key === 'Escape') back();
    else if ((e.key === 'Delete' || e.key === 'Backspace') && !field && !e.metaKey && !e.ctrlKey && !e.altKey) handled = offerRemove();
    else if (!field && !e.metaKey && !e.ctrlKey && !e.altKey && (e.key === 'p' || e.key === 'P') && S.mode === 'picking') setTool('pick');
    else if (!field && !e.metaKey && !e.ctrlKey && !e.altKey && (e.key === 'i' || e.key === 'I') && loopOwned() && S.mode === 'picking') setTool('insert');
    else if (S.mode === 'ready' && !field) {
      if (e.key === 'ArrowRight') flip(1);
      else if (e.key === 'ArrowLeft') flip(-1);
      else if (e.key === 'c' || e.key === 'C') { if (!e.metaKey && !e.ctrlKey && S.snap && !inserting()) toggleCompare(); else handled = false; }
      else if (e.key === 'Enter' && !(inner instanceof Element && inner.closest('button'))) void keep();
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
    if (mode !== 'asking') S.actionsOpen = false;
    draw();
  }

  function renderGbar() {
    const { gbar } = $;
    const show = S.mode !== 'off' && S.mode !== 'notice';
    const hasLoop = Boolean(LP);
    const tool = currentTool();
    const eng = LP?.engine ?? 'instant';
    const dotOn = Boolean(LP?.active);
    const th = effectiveTheme();
    const key = `${show}|${hasLoop}|${tool}|${eng}|${dotOn}|${th}`;
    if (gbar.dataset.key === key) return;
    gbar.dataset.key = key;
    gbar.hidden = !show;
    if (!show) { gbar.innerHTML = ''; return; }
    const modes = hasLoop
      ? [['pick', 'Pick', 'Pick element (P)'], ['insert', 'Insert', 'Insert element (I)'], ['remove', 'Remove', 'Remove element'], ['note', 'Note', 'Pin a note']]
      : [['pick', 'Pick', 'Pick element (P)']];
    const modeHtml = modes.map(([id, label, title]) => `<button type="button" class="g-mode" data-mode="${id}" aria-pressed="${tool === id}" title="${title}">${ICON[id]}<span class="ml">${label}</span></button>`).join('');
    const nextTheme = th === 'dark' ? 'light' : 'dark';
    const themeBtn = `<button type="button" class="ck icon quiet" data-a="theme" aria-label="Switch bar to ${nextTheme} mode" title="Switch bar to ${nextTheme} mode">${th === 'dark' ? ICON.sun : ICON.moon}</button>`;
    const rightHtml = hasLoop
      ? `<span class="g-sep" aria-hidden="true"></span><div class="eng-strip" role="group" aria-label="Engine">
          <button type="button" class="eng-btn" data-engine="instant" aria-pressed="${eng === 'instant'}" title="Instant preview (~2s)"><span class="eng-led" aria-hidden="true"></span>Instant</button>
          <button type="button" class="eng-btn" data-engine="designer" aria-pressed="${eng === 'designer'}" title="Your coding agent"><span class="eng-led" aria-hidden="true"></span>Designer</button>
        </div>${themeBtn}`
      : `<span class="g-sep" aria-hidden="true"></span>${themeBtn}<button type="button" class="ck icon quiet" data-a="close-live" aria-label="Close Live" title="Close Live">${ICON.x}</button>`;
    gbar.innerHTML = `<span class="g-brand" title="${dotOn ? 'Impeccable Live · Designer connected' : 'Impeccable Live'}">${BRAND}<span class="g-dot ${dotOn ? '' : 'off'}" aria-hidden="true"></span></span>
      <span class="g-sep" aria-hidden="true"></span>
      <div class="g-modes" role="group" aria-label="Modes">${modeHtml}</div>${rightHtml}`;
  }

  function positionActionPop() {
    if (!$ || $.actPop.hidden) return;
    const { actPop, pa } = $;
    const trig = pa.querySelector('[data-a="actions"]');
    const tr = trig ? trig.getBoundingClientRect() : pa.getBoundingClientRect();
    const cr = pa.getBoundingClientRect();
    const pw = actPop.offsetWidth, ph = actPop.offsetHeight;
    const top = cr.top - ph - 10 >= 8 ? cr.top - ph - 10 : Math.min(innerHeight - ph - 8, cr.bottom + 10);
    const left = Math.max(8, Math.min(innerWidth - pw - 8, tr.right - pw));
    box(actPop, left, Math.max(8, top));
  }

  function renderActionPop() {
    if (!$) return;
    const { actPop } = $;
    const show = Boolean(S.actionsOpen && S.mode === 'asking' && currentTool() === 'pick' && !pausedLoop());
    if (!show) { actPop.hidden = true; return; }
    actPop.innerHTML = `<div class="act-head"><span>Impeccable action</span>${S.action ? '<button type="button" data-act="">Clear</button>' : ''}</div>
      <div class="act-grid">${ACTIONS.map(([id, label, icon]) => `<button type="button" class="act-item" role="menuitemradio" aria-checked="${S.action === id}" data-act="${id}">${svg(icon)}<span>${esc(label)}</span></button>`).join('')}</div>`;
    actPop.hidden = false;
    positionActionPop();
  }

  /** Renders the global bar, contextual bar and popover; positions are `place`'s. */
  function draw() {
    if (!host) return;
    const paused = pausedLoop();
    $.ui.classList.toggle('blurred', paused);
    $.gbar.inert = $.pa.inert = $.actPop.inert = paused;
    if (paused && $.root.activeElement) { $.root.activeElement.blur?.(); if (document.activeElement === host) host.blur?.(); }
    if (S.theme) $.ui.setAttribute('data-bar-theme', S.theme);
    else $.ui.removeAttribute('data-bar-theme');
    renderGbar();

    const { pa } = $;
    const busy = S.streaming;
    const tool = currentTool();
    const eng = LP?.engine ?? 'instant';
    const engWord = eng === 'instant' ? 'Instant' : 'Designer';
    const label = S.pick?.label ?? (S.el ? labelOf(S.el) : 'Element');
    let h = '';

    if (S.mode === 'asking' && S.el) {
      const err = S.line ? `<div class="c-err" role="status"><span>${esc(S.line)}</span></div>` : '';
      if (tool === 'insert') {
        const pl = LP?.place ?? 'after';
        h = `<div class="cbar">${err}<form class="crow">
          <button type="button" class="sel-pill" data-a="clear-pick" title="Clear anchor"><span class="sp-name">${esc(pl)} ${esc(label)}</span><span class="sp-clear">× Clear</span></button>
          <div class="vstrip text-keys" role="group" aria-label="Placement">${['before', 'inside', 'after'].map((p) => `<button type="button" data-place="${p}" aria-pressed="${pl === p}">${p[0].toUpperCase() + p.slice(1)}</button>`).join('')}</div>
          <input class="c-inp" placeholder="Describe what to add…" aria-label="Describe what to add" autocomplete="off" value="${esc(S.ask)}">
          <button type="submit" class="ck gold" data-a="go" title="Create with ${engWord}">Create</button>
        </form></div>`;
      } else if (tool === 'remove') {
        h = `<div class="cbar">${err}<div class="crow">
          <span class="c-strong">Remove ${esc(label)}?</span>
          <span class="c-meta">${LP?.removing ? 'Removing…' : 'via Designer'}</span>
          <button type="button" class="ck quiet" data-a="clear-pick">Cancel</button>
          <button type="button" class="ck danger" data-a="confirm-remove" ${LP?.removing ? 'disabled' : ''}>Remove</button>
        </div></div>`;
      } else if (tool === 'note') {
        h = `<div class="cbar">${err}<div class="crow">
          <button type="button" class="sel-pill" data-a="clear-pick" title="Clear selection"><span class="sp-name">Note · ${esc(label)}</span><span class="sp-clear">× Clear</span></button>
          <span class="c-meta">Element captured for Loop</span>
          <button type="button" class="ck quiet" data-a="done">Done</button>
        </div></div>`;
      } else {
        const actText = actionLabel(S.action) || 'Action';
        h = `<div class="cbar">${err}<form class="crow">
          <button type="button" class="sel-pill" data-a="clear-pick" title="Clear selection"><span class="sp-name">${esc(label)}</span><span class="sp-clear">× Clear</span></button>
          <input class="c-inp" placeholder="Describe a change…" aria-label="Describe a change" autocomplete="off" value="${esc(S.ask)}">
          <button type="button" class="ck act-trig ${S.action ? 'chosen' : ''}" data-a="actions" aria-expanded="${S.actionsOpen}" aria-haspopup="menu"><span class="act-dot"></span><span>${esc(actText)}</span>${ICON.chev}</button>
          <button type="submit" class="ck gold icon" data-a="go" aria-label="Draw with ${engWord}" title="Draw with ${engWord}">${ICON.go}</button>
        </form></div>`;
      }
    } else if (S.mode === 'working') {
      const what = tool === 'insert' ? 'Inserting' : (actionLabel(S.action) || 'Drawing');
      const who = LP?.drewWith === 'designer' ? 'Designer is drawing…' : 'Instant preview…';
      h = `<div class="cbar"><div class="crow">
        <span class="c-strong">${esc(what)}</span>
        <span class="dots" aria-hidden="true"><i class="now"></i><i></i><i></i></span>
        <span class="c-meta" role="status">${esc(who)}</span>
        <button type="button" class="ck quiet" data-a="stop">Stop</button>
      </div></div>`;
    } else if (S.mode === 'ready') {
      const isIns = Boolean(inserting());
      const strip = ['Original', ...S.versions.map((_, i) => String(i + 1))].map((lbl, i) => `<button type="button" data-v="${i}" aria-pressed="${S.cur === i}" aria-label="${esc(i ? `Version ${i}` : 'Original')}">${esc(lbl)}</button>`).join('');
      const status = S.line ? `<div class="c-err" role="status"><span>${esc(S.line)}</span>${S.keepRefused && LP?.drewWith === 'instant' ? '<button type="button" class="ck key" data-a="copy-kept">Copy instead</button>' : ''}</div>` : '';
      h = `<div class="cbar" aria-busy="${busy}">${status}<div class="crow">
        <button type="button" class="ck icon quiet" data-a="prev" aria-label="Previous version">${ICON.prev}</button>
        <div class="vstrip" role="group" aria-label="Versions">${strip}</div>
        <button type="button" class="ck icon quiet" data-a="next" aria-label="Next version">${ICON.next}</button>
        ${busy ? '<span class="c-meta">Drawing…</span>' : ''}
        ${S.snap && !isIns ? `<button type="button" class="ck" data-a="cmp" aria-pressed="${S.cmp}" aria-label="Compare">${ICON.cmp}<span class="label">Compare</span></button>` : ''}
        <button type="button" class="ck icon quiet" data-a="steer" aria-label="Steer" title="Steer">${ICON.edit}</button>
        <button type="button" class="ck gold" data-a="keep" ${S.cur ? '' : 'disabled'}>${ICON.check}Keep</button>
        <button type="button" class="ck icon quiet" data-a="discard" aria-label="Discard" title="Discard">${ICON.x}</button>
      </div></div>`;
    } else if (S.mode === 'kept') {
      const msg = S.keptMsg || 'Copied for your coding agent';
      h = `<div class="cbar"><div class="crow" role="status">
        <span class="c-check">${ICON.check}</span>
        <span class="c-strong">${esc(msg)}</span>
        <button type="button" class="ck quiet" data-a="done">Done</button>
      </div></div>`;
    } else if (S.mode === 'notice') {
      const n = S.notice;
      const acts = n.code ? `<code class="cmd">${esc(n.code)}</code><button type="button" class="ck key" data-a="copy">${esc(S.copied || 'Copy')}</button>`
        : n.act ? `<button type="button" class="ck key" data-a="${esc(n.act[0])}">${esc(n.act[1])}</button>` : '';
      h = `<div class="note"><span class="txt" role="status">${esc(n.line)}</span>${acts ? `<span class="acts">${acts}</span>` : ''}
        <button type="button" class="ck icon quiet" data-a="close" aria-label="Close">${ICON.x}</button></div>`;
    }

    const key = `${S.mode}|${tool}|${eng}|${LP?.place}|${LP?.removing}|${LP?.drewWith}|${S.action}|${S.line}|${S.keptMsg}|${S.keepRefused}|${S.versions.length}|${S.cur}|${S.cmp}|${busy}|${Boolean(S.snap)}|${label}|${S.notice?.line}|${S.copied}`;
    if (pa.dataset.key !== key) {
      const focused = $.root.activeElement?.dataset?.v ?? $.root.activeElement?.dataset?.a;
      pa.dataset.key = key;
      pa.innerHTML = h;
      pa.hidden = !h;
      if (focused) pa.querySelector(`[data-v="${focused}"], [data-a="${focused}"]`)?.focus({ preventScroll: true });
      S.fresh = 0;
    } else {
      const trig = pa.querySelector('[data-a="actions"]');
      if (trig) trig.setAttribute('aria-expanded', String(S.actionsOpen));
    }
    $.run.toggleAttribute('hidden', !(busy && (S.mode === 'working' || S.mode === 'ready')));
    $.ring.classList.toggle('hover-only', picking());
    $.ring.classList.toggle('rm', Boolean(LP?.removing) || (tool === 'remove' && Boolean(S.el) && !pausedLoop()));
    $.ring.classList.toggle('note-ring', tool === 'note' && Boolean(S.el || S.hover));
    $.cmpL.textContent = `Version ${S.cur}`;
    drawCheck();
    place();
    renderActionPop();
    if (loopOwned()) report();
  }

  const px = (n) => `${Math.round(n)}px`;
  function box(node, left, top, width, height) {
    node.style.left = px(left); node.style.top = px(top);
    if (width !== undefined) { node.style.width = px(width); node.style.height = px(height); }
  }

  /** Puts the outline, insert rail, travelling light, tag, contextual bar and Compare where the element is now. */
  function place() {
    if (!host) return;
    const { ring, insRail, run, tag, pa, gbar, was, cmpH, cmpO, cmpL } = $;
    if (S.el && !S.el.isConnected && !document.querySelector('[data-live-variant]')) {
      S.el = null; S.pick = null; set(currentTool() === 'browse' ? 'browsing' : 'picking'); return;
    }
    const tool = currentTool();
    const anchor = picking() ? S.hover : shownRoot();
    const pinned = S.mode === 'kept' ? S.el : anchor;
    const r = anchor?.getBoundingClientRect();
    const showRun = Boolean(r && !run.hasAttribute('hidden'));
    const showInsRail = Boolean(r && tool === 'insert' && S.mode !== 'ready' && S.mode !== 'kept' && !showRun);
    ring.hidden = !r || S.cmp || showRun || showInsRail || S.mode === 'kept';
    insRail.hidden = !showInsRail;
    // Hover tag shows while picking in Pick/Remove/Note (not Browse, not when Insert rail or selection pill already names it).
    tag.hidden = !r || !picking() || S.cmp || showInsRail;
    if (r) {
      const w = r.width + 6, h = r.height + 6;
      box(ring, r.left - 3, r.top - 3, w, h);
      if (showInsRail) {
        const pl = picking() ? placeOf(anchor, S.point ? { x: S.point[0], y: S.point[1] } : null) : (LP?.place ?? 'after');
        const y = pl === 'before' ? r.top - 2 : pl === 'inside' ? r.top + 14 : r.bottom + 2;
        const lbl = picking() ? labelOf(anchor) : (S.pick?.label ?? 'ELEMENT');
        insRail.dataset.label = `INSERT ${pl.toUpperCase()} · ${lbl.toUpperCase()}`;
        box(insRail, r.left, y, r.width, 3);
      }
      if (!tag.hidden) {
        tag.textContent = labelOf(anchor);
        const left = Math.max(r.left - 3, 4), th = tag.offsetHeight, above = r.top - 6 - th;
        box(tag, left, above >= 4 ? above : Math.min(Math.max(r.top + 4, 4), r.bottom - th));
      }
      box(run, r.left - 3, r.top - 3, w, h);
      run.setAttribute('width', w); run.setAttribute('height', h);
      for (const rect of run.querySelectorAll('rect')) {
        rect.setAttribute('x', 1.5); rect.setAttribute('y', 1.5);
        rect.setAttribute('width', Math.max(0, w - 3)); rect.setAttribute('height', Math.max(0, h - 3));
      }
    }
    if (S.mode === 'notice' && !pa.hidden) box(pa, Math.max(8, (innerWidth - pa.offsetWidth) / 2), innerHeight - pa.offsetHeight - 16);
    const p = pinned?.getBoundingClientRect();
    if (p && !pa.hidden && S.mode !== 'notice') {
      const pw = pa.offsetWidth, ph = pa.offsetHeight, gap = 12;
      const reserveBottom = gbar.hidden ? 12 : (gbar.offsetHeight || 44) + 28;
      const below = p.bottom + gap;
      const above = p.top - gap - ph;
      const side = below + ph <= innerHeight - reserveBottom ? below : above >= 12 ? above : innerHeight - ph - reserveBottom;
      const top = Math.max(12, Math.min(innerHeight - ph - reserveBottom, side));
      box(pa, Math.max(8, Math.min(innerWidth - pw - 8, p.left + p.width / 2 - pw / 2)), top);
      positionActionPop();
    }
    placeCheck(r);
    const comparing = S.cmp && S.cur > 0 && S.snap && r;
    was.hidden = cmpH.hidden = cmpO.hidden = cmpL.hidden = !comparing;
    if (comparing) {
      const s = S.snap;
      const x = r.left + S.cx * r.width;
      const ww = Math.max(0, r.width - s.dx), wh = Math.max(0, r.height - s.dy);
      box(was, r.left + s.dx, r.top + s.dy, ww, wh);
      const paper = 'linear-gradient(var(--i-paper), var(--i-paper))';
      was.style.backgroundImage = `${paper}, ${paper}, url("${s.url}")`;
      was.style.backgroundSize = `100% 100%, 100% 100%, ${s.vw}px ${s.vh}px`;
      was.style.backgroundPosition = `0 ${s.h}px, ${s.w}px 0, ${-s.x}px ${-s.y}px`;
      was.style.clipPath = `inset(0 ${Math.max(0, r.left + s.dx + ww - x)}px 0 0)`;
      const pillTop = pa.hidden ? Infinity : pa.getBoundingClientRect().top;
      const gbarTop = gbar.hidden ? Infinity : gbar.getBoundingClientRect().top;
      const barTop = Math.min(pillTop, gbarTop);
      const bottom = Math.min(r.bottom, innerHeight, barTop > r.top ? barTop - 8 : Infinity);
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

  /* --------------------------- Check on the pick --------------------------- */

  // Check is a key on the pick's own corner. It runs by itself once a pick settles, then again on each press,
  // and measures what is on view: the pick, or the version showing. Its result names what it measured and keeps that
  // name; the numbered marks show only while that same thing is on view. Rows stay in this closed root: nothing of them
  // goes to Loop.
  const CHECK_SOON_MS = 300;
  const KINDS = { design: 'Design', alignment: 'Alignment', optical: 'Optical' };
  const FAILED = {
    timeout: 'Check couldn’t finish: the page took too long to measure.',
    gone: 'Check couldn’t find the pick on the page.',
    moved: 'What’s on view changed while Check measured.',
    page: 'Check couldn’t measure this page.',
  };
  let checkTimer = 0;
  /** S.chk: { gen, on: the version's number or 0, draw, state: measuring | done | failed, rows, checked, missed, why, open } */
  const onView = () => (S.cur ? { on: S.cur, draw: S.draw } : { on: 0, draw: 0 });
  const sameView = (c) => c.on === onView().on && c.draw === onView().draw;
  const checkable = () => Boolean(LP && LP.mode === 'pick' && !LP.removing && S.el && S.pick && !picking());

  /** What Check measures, as a selector naming exactly that element on the page, or null. */
  function checkTarget() {
    const selector = S.cur ? '[data-live-variant] > .v-root' : S.pick?.selector;
    const node = S.cur ? shownRoot() : S.el;
    if (!selector || !node?.isConnected) return null;
    try {
      const all = document.querySelectorAll(selector);
      return all.length === 1 && all[0] === node ? { node, selector } : null;
    } catch { return null; }
  }

  function checkNow() {
    clearTimeout(checkTimer);
    if (!checkable() || !loopOwned()) return;
    const base = { gen: selGen, ...onView(), viewGen, open: true };
    const target = checkTarget();
    if (!target) { S.chk = { ...base, state: 'failed', why: 'gone' }; draw(); return; }
    const mine = { ...base, state: 'measuring' };
    S.chk = mine;
    draw();
    const done = (a) => answered(mine, target, a);
    chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, check: { selector: target.selector } } }).then(done, () => done(null));
  }

  function answered(mine, target, a) {
    // A newer check, a new pick, or Loop gone: this answer is no one's.
    if (S.chk !== mine) return;
    // Another check of the tab took over (the side panel's): nothing is said, and the key is there to press again.
    if (a?.why === 'replaced') { S.chk = null; draw(); return; }
    // A result only for what was measured: a version shown at any point while it measured (even and back), or the pick
    // gone, is said, never shown.
    if (!sameView(mine) || mine.viewGen !== viewGen || checkTarget()?.node !== target.node) { S.chk = { ...mine, state: 'failed', why: 'moved' }; draw(); return; }
    if (!a?.ok) { S.chk = { ...mine, state: 'failed', why: a?.why === 'timeout' || a?.why === 'gone' ? a.why : 'page' }; draw(); return; }
    const rows = (Array.isArray(a.rows) ? a.rows : []).map((r) => ({ n: r.n, kind: r.kind, what: String(r.what ?? ''), fix: String(r.fix ?? ''), detail: String(r.detail ?? ''), where: String(r.where ?? ''), box: r.box ?? null }));
    const known = (list) => (Array.isArray(list) ? list.filter((k) => k in KINDS) : []);
    S.chk = { ...mine, state: 'done', rows, checked: known(a.checked), missed: known(a.missed) };
    draw();
  }

  /** What was measured, in the list's head and what's copied: the pick by its name, or the version by its number. */
  const checkedWhat = (c) => (c.on ? `Version ${c.on}` : inSecret() ? S.el.localName : S.pick.label);

  const mentionsSecret = (text, hidden) => {
    if (!text || !hidden.size) return false;
    const plain = O().unescape(text);
    for (const name of hidden) {
      if (plain.includes(name)) return true;
      const raw = name.slice(1);
      if (raw.length >= 2 && new RegExp(`(?:^|[^\\w-])${raw.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}(?=$|[^\\w-])`).test(plain)) return true;
    }
    return false;
  };

  const rowNote = (r, hidden) => r.fix || (!inSecret() && !mentionsSecret(r.where, hidden) && !mentionsSecret(r.detail, hidden) ? r.detail : '');

  /** The list for the agent: each miss with where it is on the pick, then what wasn't checked. */
  function checkText() {
    const c = S.chk;
    const hidden = secretNames();
    const named = (where) => where && !c.on && !mentionsSecret(where, hidden);
    return [`Check of ${checkedWhat(c)}, measured in the browser:`,
      ...c.rows.map((r) => { const n = rowNote(r, hidden); return `${r.n}. ${r.what}${n ? ` (${n})` : ''}, ${KINDS[r.kind] ?? r.kind}${named(r.where) ? `: ${r.where}` : ''}`; }),
      ...c.missed.map((k) => `${KINDS[k]} wasn't checked.`)].join('\n');
  }

  /** Fix: the designer draws again from the pick, steered by what Check measured (its words and amounts, no selectors). */
  function fixChecked() {
    const c = S.chk;
    if (!c || c.on || !c.rows.length || !loopOwned()) return;
    const hidden = secretNames();
    const steer = `Fix what Check measured: ${c.rows.map((r) => { const n = rowNote(r, hidden); return `${r.what}${n ? ` (${n})` : ''}`; }).join('; ')}`.slice(0, 1800);
    c.open = false;
    if (LP.engine === 'instant') { LP.drewWith = 'instant'; void go(null, steer); } else loopDraw(steer);
  }

  function drawCheck() {
    const show = checkable();
    if (!show || (S.chk && S.chk.gen !== selGen)) { S.chk = null; S.hot = 0; }
    const c = S.chk;
    $.chk.hidden = !show;
    const count = c?.state === 'done' && c.rows.length ? c.rows.length : 0;
    const keyKey = `${c?.state}|${count}|${Boolean(c?.open)}`;
    if ($.chk.dataset.key !== keyKey) {
      $.chk.dataset.key = keyKey;
      $.chk.innerHTML = `Check${count ? `<b>${count}</b>` : ''}`;
      $.chk.setAttribute('aria-label', count ? `Check, ${count} found` : 'Check');
      $.chk.setAttribute('aria-expanded', String(Boolean(c?.open && c.state !== 'measuring')));
      $.chk.setAttribute('aria-busy', String(c?.state === 'measuring'));
    }
    const listKey = c?.open ? `${c.gen}|${c.on}|${c.draw}|${c.state}|${c.why}|${count}|${Boolean(c.copied)}` : '';
    if ($.list.dataset.key !== listKey) {
      $.list.dataset.key = listKey;
      $.list.innerHTML = c?.open ? checkList(c) : '';
      $.list.hidden = !c?.open;
      $.marks.innerHTML = c?.state === 'done' ? c.rows.filter((r) => r.box).map((r) => `<div class="mk" data-m="${r.n}"></div><span class="num mn" data-m="${r.n}">${r.n}</span>`).join('') : '';
      S.hot = 0;
    }
  }

  function checkList(c) {
    const head = (status) => `<div class="lhead"><b>Check</b><span>${esc(checkedWhat(c))}${status ? ` · ${status}` : ''}</span>
      <button type="button" class="ck icon quiet" data-c="close" aria-label="Close">${ICON.x}</button></div>`;
    if (c.state === 'measuring') return `${head('measuring')}`;
    if (c.state === 'failed') return `${head('')}<div class="say" role="status">${esc(FAILED[c.why] ?? FAILED.page)}</div>
      <div class="foot"><span></span><button type="button" class="ck key" data-c="again">Check again</button></div>`;
    const rows = c.rows.map((r) => `<button type="button" class="ck row" data-n="${r.n}"><span class="num">${r.n}</span><span>${esc(r.what)}${!r.fix && r.detail ? `<small class="d">${esc(r.detail)}</small>` : ''}</span>
      <span class="m">${esc(r.fix)}</span><span class="w">${esc(KINDS[r.kind] ?? r.kind)}</span></button>`).join('');
    // Each kind that ran and found nothing says so in one row; each that couldn't run says that, plainly.
    const fine = c.checked.filter((k) => !c.rows.some((r) => r.kind === k));
    const still = (fine.length ? `<div class="row still"><span></span><span>${fine.map((k, i) => (i ? KINDS[k].toLowerCase() : KINDS[k])).join(', ')}</span><span class="m">fine</span><span></span></div>` : '')
      + c.missed.map((k) => `<div class="row still"><span></span><span>${KINDS[k]} wasn’t checked</span><span></span><span></span></div>`).join('');
    const foot = c.rows.length
      ? `<div class="foot"><button type="button" class="ck key" data-c="copy">${c.copied ? 'Copied' : 'Copy'}</button>${c.on ? '' : '<button type="button" class="ck key" data-c="fix">Fix</button>'}</div>`
      : c.missed.length ? '<div class="foot"><span></span><button type="button" class="ck key" data-c="again">Check again</button></div>' : '';
    return `${head('measured')}<div role="list">${rows}</div>${still}${foot}`;
  }

  function markHot() {
    for (const el of $.marks.children) el.classList.toggle('on', Number(el.dataset.m) === S.hot);
    for (const el of $.list.querySelectorAll('.row[data-n]')) el.classList.toggle('on', Number(el.dataset.n) === S.hot);
  }

  /** The key on the pick's top corner (or beside tag); the list beside the pick; the marks on their parts. */
  function placeCheck(r) {
    const { chk, list, marks, tag, pa, gbar } = $;
    if (!chk.hidden) {
      if (!r || S.cmp) chk.style.visibility = 'hidden';
      else {
        chk.style.visibility = '';
        if (!tag.hidden) {
          const t = tag.getBoundingClientRect();
          box(chk, Math.min(t.right + 4, innerWidth - chk.offsetWidth - 4), t.top);
        } else {
          const left = Math.max(r.left - 3, 4), cw = chk.offsetWidth, ch = chk.offsetHeight, above = r.top - 6 - ch;
          const bar = !pa.hidden ? pa.getBoundingClientRect() : null;
          const blocked = bar && bar.bottom > above && bar.top < above + ch && bar.right > left && bar.left < left + cw;
          box(chk, Math.min(left, innerWidth - cw - 4), above >= 4 && !blocked ? above : Math.min(Math.max(r.top + 4, 4), r.bottom - ch));
        }
      }
    }
    if (!list.hidden && r) {
      const lw = list.offsetWidth, lh = list.offsetHeight, gap = 12, edge = 8;
      const reserveBottom = gbar.hidden ? edge : (gbar.offsetHeight || 44) + 24;
      const side = r.left - gap - lw >= edge ? r.left - gap - lw : r.right + gap + lw <= innerWidth - edge ? r.right + gap : null;
      if (side !== null) box(list, side, Math.max(edge, Math.min(innerHeight - lh - reserveBottom, r.top)));
      else {
        const top = r.bottom + gap + lh <= innerHeight - reserveBottom ? r.bottom + gap : r.top - gap - lh >= edge ? r.top - gap - lh : innerHeight - lh - reserveBottom;
        box(list, Math.max(edge, Math.min(innerWidth - lw - edge, r.left)), Math.max(edge, top));
      }
    }
    const c = S.chk;
    const marking = Boolean(r && c?.state === 'done' && c.open && sameView(c));
    marks.hidden = !marking;
    if (!marking) return;
    for (const el of marks.querySelectorAll('.mk')) {
      const b = c.rows.find((row) => row.n === Number(el.dataset.m))?.box;
      if (b) box(el, b.x - scrollX - 3, b.y - scrollY - 3, b.w + 6, b.h + 6);
    }
    for (const el of marks.querySelectorAll('.mn')) {
      const b = c.rows.find((row) => row.n === Number(el.dataset.m))?.box;
      if (!b) continue;
      // On the whole pick, the number takes its top-right corner: the top-left holds Check.
      const whole = Math.abs(b.x - scrollX - r.left) < 6 && Math.abs(b.y - scrollY - r.top) < 6;
      box(el, whole ? b.x - scrollX + b.w - el.offsetWidth + 3 : b.x - scrollX - 3, b.y - scrollY - el.offsetHeight / 2 - 3);
    }
  }

  /* ------------------------------- Loop bridge ------------------------------- */

  // Loop owns the designer bridge for this tab while Chrome is focused on a bound local app.
  // Across blur or lease lapse, Loop pauses ownership while keeping the bar dimmed in place and preserving versions;
  // hard close (disconnect, account change, navigation) restores the DOM and unmounts cleanly.
  let LP = null; // { active, ownerGen, until, drawId, ids, last, rev, mode, engine, drewWith, place, removing, offered }
  let startedByLoop = false;
  const loopOwned = () => Boolean(LP?.active);
  let selGen = 0;
  let leaseTimer = 0;
  const O = () => L.outbound;
  const inSecret = () => { for (let el = S.el; el; el = parentComposed(el)) if (isSensitiveNode(el)) return true; return false; };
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
      ...(LP?.drewWith ? { drewWith: LP.drewWith } : {}),
      ...(S.action && ACTION_IDS.has(S.action) ? { action: S.action } : {}),
      ...(S.snap ? { canCompare: true } : {}),
      ...(S.cmp && S.cur > 0 && S.snap ? { comparing: true } : {}),
      pick: S.el && S.pick ? { name: inSecret() ? S.el.localName : S.pick.label, ...(S.pick.hash ? { hash: S.pick.hash } : {}), ...(r ? { rect: { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) } } : {}),
        ...(LP?.mode === 'insert' && LP.place ? { place: LP.place } : {}) } : null,
      viewport: { w: innerWidth, h: innerHeight },
      versions: LP ? ids().map((vid, i) => ({ id: vid, n: i + 1, ...(S.versions[i]?.dropped ? { dropped: S.versions[i].dropped } : {}) })) : [],
      shownVariantId: LP && S.cur ? ids()[S.cur - 1] ?? null : null,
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

  const ids = () => (LP?.drewWith === 'instant' ? S.versions.map((_, i) => `instant-${S.draw}-${i + 1}`) : LP?.ids ?? []);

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
      if (S.mode === 'working') {
        dropDraw();
        if (port && S.streaming) send({ stop: true });
        S.draw++; S.streaming = false; S.versions = []; S.cur = 0; S.cmp = false;
        restoreView();
        S.mode = S.el ? 'asking' : LP.mode === 'browse' ? 'browsing' : 'picking';
      }
      const rehash = Boolean(LP.hashV2) !== nextV2;
      LP.active = true;
      LP.ownerGen = ownerGen;
      LP.until = Date.now() + ms;
      LP.last = '';
      LP.rev = 0;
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
    if (S.mode === 'working' || S.mode === 'ready') {
      stop();
      S.draw++; S.streaming = false; S.versions = []; S.cur = 0; S.cmp = false;
      restoreView();
    }
    LP = { active: true, ownerGen, until: Date.now() + ms, drawId: null, ids: [], last: '', rev: 0, mode: 'browse', engine: 'designer', drewWith: null, place: null, removing: false, offered: false, hashV2: nextV2 };
    clearInterval(leaseTimer);
    leaseTimer = setInterval(() => { if (LP?.active && Date.now() > LP.until) pauseLoop(); }, 500);
    if (!host) mount();
    S.notice = null;
    if (S.el && S.pick) { pinPick(S.pick); LP.mode = 'pick'; set('asking'); return; }
    set('browsing');
  }

  function pauseLoop() {
    if (!LP?.active) return;
    clearInterval(leaseTimer);
    clearTimeout(checkTimer);
    LP.active = false;
    LP.ownerGen = null;
    LP.until = 0;
    LP.last = '';
    LP.removing = false;
    S.hover = null;
    S.actionsOpen = false;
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

  function teardownLoop() {
    if (!LP && !startedByLoop) return;
    clearInterval(leaseTimer);
    LP = null;
    startedByLoop = false;
    close();
  }

  function loopDraw(steer, action = null) {
    if (!S.el || !S.pick) return 'stale';
    dropDraw();
    const act = action && ACTION_IDS.has(action) ? action : null;
    const trimmed = steer == null ? '' : String(steer).trim();
    const effectiveSteer = act ? (trimmed ? `/${act}: ${trimmed}` : `/${act}`) : (steer == null ? null : String(steer));
    LP.drewWith = 'designer';
    S.action = act; S.actionsOpen = false; S.keepRefused = false;
    S.draw++; S.streaming = true; S.versions = []; S.cur = 0; S.cmp = false; S.line = '';
    restoreView();
    S.sight = false;
    set('working');
    const out = O().element(S.pick.html, S.pick.css, { secret: inSecret(), hidden: secretNames() });
    const element = { name: inSecret() ? S.el.localName : S.pick.label, html: out.html, css: out.css };
    const at = S.draw;
    const gen = LP.ownerGen;
    void takeSnap().then((snap) => {
      if (S.draw !== at) return;
      if (snap) S.snap = snap;
      if (S.mode === 'ready' && S.cur && !document.querySelector('[data-live-variant]')) showCurrent();
      draw();
    });
    chrome.runtime.sendMessage({ liveLoop: { ownerGen: gen, draw: { element, steer: effectiveSteer, ...(act ? { action: act } : {}) } } }).then((r) => {
      if (!LP?.active || LP.ownerGen !== gen || S.draw !== at) return;
      if (r?.ok) { LP.drawId = r.drawId; draw(); } else fail('failed');
    }, () => { if (LP?.active && S.draw === at) fail('failed'); });
    return 'done';
  }

  function loopVersions({ drawId, variants }) {
    if (drawId !== LP.drawId || S.mode !== 'working') return;
    const sorted = [...variants].sort((a, b) => a.n - b.n);
    S.versions = sorted.map((v, i) => ({ index: i, html: v.html, css: v.css ?? '', raw: { html: v.html, css: v.css ?? '' },
      dropped: L.sanitize.scoped(v.css ?? '', `count-${i}`, S.pick.urls).dropped }));
    LP.ids = sorted.map((v) => v.id);
    S.streaming = false;
    S.mode = 'ready'; S.cur = 1;
    // If Compare's original capture is still in flight, mount the version the instant capture finishes so Compare never snapshots a preview.
    if (!snapInFlight) showCurrent();
    draw();
  }

  function removed(outcome, atGen) {
    if (!LP?.removing || LP.removing !== atGen || atGen !== selGen || !S.el) return;
    LP.removing = false;
    if (LP.offered) { LP.mode = 'pick'; LP.offered = false; }
    if (outcome !== 'refused') {
      const name = S.pick?.label ?? 'element';
      S.el.style.setProperty('display', 'none', 'important');
      S.el = null; S.pick = null; S.keptMsg = `Removed ${name}`;
      set(LP.mode === 'browse' ? 'browsing' : 'picking');
      return;
    }
    S.line = 'Your agent didn’t take it';
    draw();
  }

  function loopCmd(cmd, atGen) {
    if (atGen !== selGen) return { outcome: 'stale' };
    if (cmd.kind === 'mode') {
      if (S.mode === 'working' || S.mode === 'ready' || S.versions.length) stop();
      restoreView();
      selGen++;
      LP.mode = cmd.mode; LP.place = null; LP.removing = false; LP.offered = false; LP.drewWith = null;
      S.el = null; S.pick = null; S.hover = null; S.action = null; S.actionsOpen = false; S.ask = ''; S.line = ''; S.snap = null;
      set(cmd.mode === 'browse' ? 'browsing' : 'picking');
      return { outcome: 'done' };
    }
    if (cmd.kind === 'engine') { LP.engine = cmd.engine; draw(); return { outcome: 'done' }; }
    if (cmd.kind === 'compare') {
      if (S.mode !== 'ready' || !S.snap || inserting()) return { outcome: 'stale' };
      toggleCompare();
      return { outcome: 'done' };
    }
    if (cmd.kind === 'place') {
      if (LP.mode !== 'insert' || !S.el) return { outcome: 'stale' };
      LP.place = cmd.place;
      if (S.cur) showCurrent();
      draw();
      return { outcome: 'done' };
    }
    if (cmd.kind === 'remove') {
      if (LP.mode !== 'remove' || !S.el || !S.pick?.hash || LP.removing) return { outcome: 'stale' };
      const out = pinnedNow();
      if (!out) return { outcome: 'stale' };
      LP.removing = selGen;
      draw();
      return { outcome: 'done', element: { name: inSecret() ? S.el.localName : S.pick.label, html: out.html, css: out.css }, hash: S.pick.hash };
    }
    const steerAction = cmd.kind === 'steer' && cmd.action && ACTION_IDS.has(cmd.action) ? cmd.action : null;
    const steerText = cmd.kind === 'steer' ? String(cmd.text ?? '').trim() : '';
    if (cmd.kind === 'steer' && !S.el && S.point && LP.mode === 'pick' && (steerText || steerAction)) {
      const under = document.elementFromPoint(...S.point);
      if (pickable(under)) take(under);
    }
    if (cmd.kind === 'steer' && LP.engine === 'instant') {
      if (!S.el || !S.pick || (!steerText && !steerAction)) return { outcome: 'stale' };
      LP.drewWith = 'instant';
      void go(steerAction, steerText);
      return { outcome: 'done' };
    }
    if (cmd.kind === 'steer') return { outcome: loopDraw(steerText || null, steerAction) };
    if (cmd.kind === 'letGo') {
      dropDraw();
      if (port) send({ stop: true });
      LP.drewWith = null;
      S.draw++; S.streaming = false; S.versions = []; S.cur = 0; S.cmp = false; S.el = null; S.pick = null; S.action = null; S.actionsOpen = false; S.ask = ''; S.line = ''; S.snap = null;
      restoreView();
      set(LP.mode === 'browse' ? 'browsing' : 'picking');
      return { outcome: 'done' };
    }
    const original = cmd.variantId === 'original' || cmd.variantId === '';
    const at = original ? 0 : ids().indexOf(cmd.variantId) + 1;
    if (!original && at === 0) return { outcome: 'stale' };
    if (cmd.kind === 'version') {
      S.cur = at;
      if (!at) S.cmp = false;
      if (at) showCurrent(); else restoreView();
      draw();
      return { outcome: 'done' };
    }
    if (cmd.kind === 'keep' && LP.drewWith === 'instant') {
      if (!at || S.mode !== 'ready' || !S.pick?.hash) return { outcome: 'stale' };
      const was = pinnedNow();
      if (!was) return { outcome: 'stale' };
      S.cur = at; showCurrent();
      const v = S.versions[at - 1];
      const kept = L.sanitize.source({ html: v.html, css: v.css }, S.pick.html, S.pick.urls);
      const out = O().element(kept.html, kept.css ?? '', { secret: inSecret(), hidden: secretNames() });
      const name = inSecret() ? S.el.localName : S.pick.label;
      S.line = 'Sent to your agent'; S.keepRefused = false;
      draw();
      return { outcome: 'done', element: { name, html: out.html, css: out.css }, original: { name, html: was.html, css: was.css }, hash: S.pick.hash };
    }
    if (cmd.kind === 'keep') {
      if (!at || !LP.drawId || cmd.drawId !== LP.drawId) return { outcome: 'stale' };
      S.cur = at; showCurrent();
      S.line = 'Sent to your agent'; S.keepRefused = false;
      draw();
      return { outcome: 'done', drawId: LP.drawId };
    }
    return { outcome: 'refused' };
  }

  globalThis.chrome?.runtime?.onMessage?.addListener((message, sender, reply) => {
    const m = message?.liveLoop;
    if (!m || sender.id !== chrome.runtime.id || sender.tab) return false;
    if (m.report) { reply({ state: stateNow() }); return false; }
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
    else if (m.keepAck?.op === 'apply') {
      const matches = m.keepAck.selGen === selGen && LP.drewWith === 'instant' && S.mode === 'ready'
        && (!m.keepAck.variantId || ids()[S.cur - 1] === m.keepAck.variantId);
      if (matches) {
        if (m.keepAck.outcome === 'applied') { S.line = 'Applied'; S.keepRefused = false; S.keptMsg = 'Applied in your coding agent'; }
        else if (m.keepAck.outcome === 'refused') { S.line = 'Your agent didn’t take it'; S.keepRefused = true; }
        else { S.line = 'Sent to your agent'; S.keepRefused = false; }
        draw();
      }
      reply({});
    }
    else if (m.keepAck && (LP.drewWith !== 'designer' || m.keepAck.drawId !== LP.drawId)) reply({});
    else if (m.keepAck) {
      if (m.keepAck.outcome === 'applied') { S.line = 'Applied'; S.keepRefused = false; S.keptMsg = 'Applied in your coding agent'; }
      else if (m.keepAck.outcome === 'refused') { S.line = 'Your agent didn’t take it'; S.keepRefused = true; }
      else { S.line = 'Sent to your agent'; S.keepRefused = false; }
      draw();
      reply({});
    }
    else reply({});
    return false;
  });

  /* ------------------------------- mount and close ------------------------------- */

  function mount() {
    host = document.createElement('div');
    host.className = 'impeccable-live';
    const root = host.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>${CSS}</style><div class="ui">
      <div class="was" hidden></div>
      <div class="ring" hidden></div>
      <div class="ins-rail" hidden></div>
      <svg class="run" hidden aria-hidden="true"><rect class="b" rx="10"/><rect class="l" rx="10" pathLength="100"/></svg>
      <div class="cmp-h" hidden><span class="grip">${ICON.grip}</span></div>
      <span class="cmp-l o" hidden>Original</span><span class="cmp-l v" hidden></span>
      <div class="marks"></div>
      <div class="tag" hidden></div>
      <button type="button" class="ck chk" hidden></button>
      <div class="checks" role="region" aria-label="Check" hidden></div>
      <div class="pa" hidden></div>
      <div class="act-pop" role="menu" aria-label="Impeccable sub-commands" hidden></div>
      <div class="gbar" role="toolbar" aria-label="Impeccable Live" hidden></div></div>`;
    const q = (s) => root.querySelector(s);
    $ = {
      root, ui: q('.ui'), ring: q('.ring'), insRail: q('.ins-rail'), run: q('.run'), tag: q('.tag'),
      chk: q('.chk'), list: q('.checks'), marks: q('.marks'),
      pa: q('.pa'), actPop: q('.act-pop'), gbar: q('.gbar'), was: q('.was'),
      cmpH: q('.cmp-h'), cmpO: q('.cmp-l.o'), cmpL: q('.cmp-l.v'),
    };
    $.chk.addEventListener('click', (e) => { if (e.isTrusted && !pausedLoop()) checkNow(); });
    $.list.addEventListener('click', (e) => {
      if (!e.isTrusted || pausedLoop() || !S.chk) return;
      const t = e.target.closest('button');
      if (!t) return;
      if (t.dataset.c === 'close') { S.chk.open = false; draw(); }
      else if (t.dataset.c === 'again') checkNow();
      else if (t.dataset.c === 'copy') { const c = S.chk; void copy(checkText()).then((how) => { if (S.chk === c) { c.copied = how === 'copied'; draw(); } }); }
      else if (t.dataset.c === 'fix') fixChecked();
    });
    // A row in hand outlines its own mark more firmly.
    const hot = (e) => { const n = Number(e.target.closest?.('[data-n]')?.dataset.n) || 0; if (S.hot !== n) { S.hot = n; markHot(); } };
    $.list.addEventListener('pointerover', hot);
    $.list.addEventListener('focusin', hot);
    $.list.addEventListener('pointerleave', () => { S.hot = 0; markHot(); });
    $.gbar.addEventListener('click', (e) => {
      if (!e.isTrusted || pausedLoop()) return;
      const modeBtn = e.target.closest('[data-mode]');
      if (modeBtn) { setTool(modeBtn.dataset.mode); return; }
      const engBtn = e.target.closest('[data-engine]');
      if (engBtn && LP) { LP.engine = engBtn.dataset.engine; draw(); return; }
      if (e.target.closest('[data-a="theme"]')) { setTheme(effectiveTheme() === 'dark' ? 'light' : 'dark'); return; }
      if (e.target.closest('[data-a="close-live"]')) close();
    });
    $.actPop.addEventListener('click', (e) => {
      if (!e.isTrusted || pausedLoop()) return;
      const item = e.target.closest('[data-act]');
      if (!item) return;
      S.action = item.dataset.act || null;
      S.actionsOpen = false;
      draw();
      $.pa.querySelector('.c-inp')?.focus({ preventScroll: true });
    });
    $.pa.addEventListener('click', (e) => {
      if (!e.isTrusted || pausedLoop()) return;
      const t = e.target.closest('button');
      if (S.actionsOpen && t?.dataset?.a !== 'actions') { S.actionsOpen = false; renderActionPop(); const trig = $.pa.querySelector('[data-a="actions"]'); if (trig) trig.setAttribute('aria-expanded', 'false'); }
      if (!t) return;
      if (t.dataset.place && LP) { LP.place = t.dataset.place; if (S.cur) showCurrent(); draw(); return; }
      if (t.dataset.v !== undefined) { S.cur = Number(t.dataset.v); if (!S.cur) S.cmp = false; S.fresh = 0; showCurrent(); draw(); return; }
      const a = t.dataset.a;
      if (a === 'actions') { S.actionsOpen = !S.actionsOpen; renderActionPop(); const trig = $.pa.querySelector('[data-a="actions"]'); if (trig) trig.setAttribute('aria-expanded', String(S.actionsOpen)); }
      else if (a === 'clear-pick') { if (S.versions.length) stop(); restoreView(); S.versions = []; S.cur = 0; S.cmp = false; S.el = null; S.pick = null; S.line = ''; S.action = null; S.ask = ''; S.actionsOpen = false; if (LP) { LP.place = null; LP.removing = false; LP.offered = false; selGen++; } set(currentTool() === 'browse' ? 'browsing' : 'picking'); }
      else if (a === 'confirm-remove') confirmRemove();
      else if (a === 'stop' || a === 'discard') discard();
      else if (a === 'prev') flip(-1);
      else if (a === 'next') flip(1);
      else if (a === 'cmp') toggleCompare();
      else if (a === 'steer') {
        if (S.streaming) { if (port) send({ stop: true }); S.draw++; S.streaming = false; }
        S.cmp = false; S.line = ''; S.keepRefused = false;
        set('asking');
        $.pa.querySelector('.c-inp')?.focus({ preventScroll: true });
      }
      else if (a === 'keep') void keep();
      else if (a === 'copy-kept') void copyCurrent();
      else if (a === 'done') { if (S.versions.length) stop(); restoreView(); S.versions = []; S.cur = 0; S.cmp = false; S.el = null; S.pick = null; S.line = ''; S.keptMsg = ''; if (LP) { LP.mode = 'browse'; LP.place = null; selGen++; } else S.tool = 'browse'; set('browsing'); }
      else if (S.mode === 'notice') pressNotice(a);
    });
    $.pa.addEventListener('submit', (e) => { e.preventDefault(); if (e.isTrusted && !pausedLoop()) submitAsk(); });
    $.pa.addEventListener('input', (e) => { if (e.target.matches('.c-inp')) S.ask = e.target.value; });
    $.cmpH.addEventListener('pointerdown', (e) => {
      if (!e.isTrusted) return;
      $.cmpH.setPointerCapture(e.pointerId);
      const move = (ev) => { const r = shownRoot().getBoundingClientRect(); S.cx = Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)); place(); };
      $.cmpH.addEventListener('pointermove', move);
      $.cmpH.addEventListener('pointerup', () => $.cmpH.removeEventListener('pointermove', move), { once: true });
    });
    for (const type of ['keydown', 'keyup', 'keypress', 'input', 'beforeinput', ...PRESSES]) host.addEventListener(type, (e) => e.stopPropagation());
    document.documentElement.append(host);
    addEventListener('pointermove', onMove, true);
    for (const type of PRESSES) addEventListener(type, onPress, true);
    addEventListener('click', onDocClick, true);
    addEventListener('keydown', onKey, true);
    if (typeof matchMedia === 'function') { schemeMql = matchMedia('(prefers-color-scheme: dark)'); schemeMql.addEventListener?.('change', onScheme); }
    loop = requestAnimationFrame(tick);
  }

  function close() {
    if (LP) {
      dropDraw();
      if (LP.active) chrome.runtime.sendMessage({ liveLoop: { ownerGen: LP.ownerGen, closed: true } }).catch(() => undefined);
      clearInterval(leaseTimer);
      LP = null;
    }
    startedByLoop = false;
    if (S.streaming) send({ stop: true });
    restoreView();
    cancelAnimationFrame(loop);
    removeEventListener('pointermove', onMove, true);
    S.point = null;
    for (const type of PRESSES) removeEventListener(type, onPress, true);
    removeEventListener('click', onDocClick, true);
    removeEventListener('keydown', onKey, true);
    schemeMql?.removeEventListener?.('change', onScheme);
    schemeMql = null;
    host?.remove();
    host = null;
    $ = null;
    port?.disconnect();
    port = null;
    clearTimeout(checkTimer);
    Object.assign(S, {
      mode: 'off', tool: 'browse', hover: null, el: null, pick: null, action: null, actionsOpen: false, ask: '',
      versions: [], cur: 0, cmp: false, streaming: false, line: '', keptMsg: '', keepRefused: false,
      snap: null, draw: S.draw + 1, sight: false, pickOverflowX: 0, notice: null, copied: false, chk: null, hot: 0,
    });
    clearVoiceWaiters();
  }

  function start() {
    if (!host) mount();
    if (S.mode === 'off' || S.mode === 'notice') { S.notice = null; S.tool = 'pick'; set('picking'); }
  }

  function setTheme(theme) {
    S.theme = theme === 'light' || theme === 'dark' ? theme : null;
    if (host) draw();
  }

  function notice(why) {
    const n = noticeOf(why);
    if (!n) { if (S.mode === 'notice') close(); return; }
    if (S.mode !== 'off' && S.mode !== 'notice') return;
    if (S.notice?.line !== n.line) S.copied = false;
    S.notice = n;
    if (!host) mount();
    set('notice');
  }

  function pressNotice(a) {
    const n = S.notice;
    if (a === 'copy') {
      void copy(n.code).then((how) => {
        if (S.notice !== n) return;
        S.copied = how === 'copied' ? 'Copied' : 'Couldn’t copy';
        draw();
        setTimeout(() => { if (S.notice === n) { S.copied = false; draw(); } }, 1600);
      });
    } else if (a === 'settings' || a === 'sign-in') send({ notice: a });
    else if (a === 'close') { send({ notice: 'closed', key: n.key }); close(); }
  }

  const VOICE_SELECTOR = 'button, a[href], input, select, textarea, h1, h2, h3, [role="button"], [role="link"], [role="tab"], section, article, nav, header, footer, aside';
  const FORM_CONTROLS = new Set(['input', 'textarea', 'select', 'option', 'output']);
  const STRIP_TAGS = new Set(['script', 'style', 'noscript', 'template']);
  const isHiddenNode = (el) => {
    if (!el || el.nodeType !== 1) return true;
    if (el.hidden || el.hasAttribute('inert') || el.getAttribute('aria-hidden') === 'true') return true;
    const cs = getComputedStyle(el);
    return cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0;
  };
  const hasHiddenAncestor = (el) => {
    for (let n = el; n && n !== document.documentElement; n = parentComposed(n)) if (isHiddenNode(n)) return true;
    return false;
  };
  const isUnsafeVoice = (el) => {
    for (let n = el; n; n = parentComposed(n)) if (isSensitiveNode(n)) return true;
    return hasSecretDescendant(el);
  };
  const safeTagOrClass = (el) => {
    const cls = [...(el.classList ?? [])][0];
    if (cls && !matchesSecretName(cls)) {
      const s = cls.replace(/[-_]+/g, ' ').trim();
      if (s) return s[0].toUpperCase() + s.slice(1);
    }
    return el.localName;
  };
  function visibleSafeText(root) {
    const parts = [];
    const walk = (node) => {
      if (!node || node === host) return;
      if (node.nodeType === 3) { parts.push(node.nodeValue ?? ''); return; }
      if (node.nodeType !== 1) return;
      if (FORM_CONTROLS.has(node.localName) || STRIP_TAGS.has(node.localName)) return;
      if (isSensitiveNode(node) || isHiddenNode(node)) return;
      for (const child of node.childNodes) walk(child);
    };
    for (const child of root.childNodes) walk(child);
    return parts.join(' ').replace(/\s+/g, ' ').trim();
  }
  const TOKEN_LIKE = /\d{4,}|[A-Za-z0-9+/_-]{24,}/;
  function safeAriaLabel(el) {
    const raw = (el.getAttribute('aria-label') ?? '').replace(/\s+/g, ' ').trim();
    return raw && !matchesSecretName(raw) && !TOKEN_LIKE.test(raw) ? raw : '';
  }
  function safeVoiceLabel(el) {
    if (isUnsafeVoice(el) || hasHiddenAncestor(el)) return '';
    if (FORM_CONTROLS.has(el.localName)) {
      const fromLabels = el.labels
        ? [...el.labels]
            .filter((l) => !hasHiddenAncestor(l) && !isUnsafeVoice(l))
            .map((l) => visibleSafeText(l))
            .filter((t) => t && !matchesSecretName(t))
            .join(' ')
        : '';
      return (fromLabels || safeAriaLabel(el) || safeTagOrClass(el) || '').replace(/\s+/g, ' ').trim();
    }
    const text = visibleSafeText(el);
    return (text || safeAriaLabel(el) || safeTagOrClass(el) || '').replace(/\s+/g, ' ').trim();
  }
  function collectVoiceElements() {
    const out = [];
    const byRef = new Map();
    const regionOf = (el) => {
      const box = el.closest('section, article, nav, header, footer, aside, [role="region"], [role="dialog"]');
      if (!box || box === el || isUnsafeVoice(box)) return undefined;
      return safeTagOrClass(box).slice(0, 60);
    };
    for (const el of document.querySelectorAll(VOICE_SELECTOR)) {
      if (out.length >= 60) break;
      if (!pickable(el) || isUnsafeVoice(el) || hasHiddenAncestor(el)) continue;
      const r = el.getBoundingClientRect();
      if (!(r.width > 0) || !(r.height > 0)) continue;
      const ref = `e${out.length + 1}`;
      const role = (el.getAttribute('role') || el.localName).slice(0, 32);
      const label = safeVoiceLabel(el).slice(0, 100);
      const region = regionOf(el);
      out.push({ ref, role, label, ...(region ? { region } : {}), badgeNumber: out.length + 1 });
      byRef.set(ref, el);
    }
    return { elements: out, byRef };
  }

  async function routeVoice(phrase, { select = true } = {}) {
    const clean = String(phrase ?? '').trim();
    if (!clean || clean.length > 300) return { ref: null, confidence: 0, element: null };
    const { elements, byRef } = collectVoiceElements();
    if (!elements.length) return { ref: null, confidence: 0, element: null };
    const atSelGen = selGen, atDraw = S.draw, atEl = S.el, atMode = S.mode;
    const id = ++voiceSeq;
    const answer = await new Promise((resolve) => {
      let done = false;
      const timer = setTimeout(() => finish({ ref: null, confidence: 0 }), VOICE_TIMEOUT_MS);
      const finish = (value) => {
        if (done) return;
        done = true;
        clearTimeout(timer);
        voiceWaiters.delete(id);
        resolve(value);
      };
      voiceWaiters.set(id, finish);
      try {
        send({ voiceElement: { id, phrase: clean, elements } });
      } catch {
        finish({ ref: null, confidence: 0 });
      }
    });
    if (selGen !== atSelGen || S.draw !== atDraw || S.el !== atEl || S.mode !== atMode) {
      return { ref: null, confidence: 0, element: null };
    }
    const element = answer?.ref ? byRef.get(answer.ref) ?? null : null;
    if (select && element?.isConnected) pick(element);
    return { ref: element ? answer.ref : null, confidence: answer?.confidence ?? 0, element };
  }

  L.pill = { start, close, notice, setTheme, collectVoiceElements, routeVoice, root: () => $?.root ?? null };
  if (L.quiet) delete L.quiet;
  else start();
})();
