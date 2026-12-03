// Live via Loop (REN-2916, pristine docs/picks/ren-2916-loop-live/ALPHA-SLICE.md, which wins over CHANNEL.md for the
// alpha): the extension's end of the native-messaging channel to Impeccable Loop. While a window whose active tab is the
// person's own app on a loopback host has focus, and Live is theirs (Pro, offered, `live:generate`), the worker opens
// the channel and proves the account through our server; only then does Loop hear where the window is and what the page
// shows. Loop takes the tab over only where the person's own designer is bound (`own`, for one snapshot it was sent);
// only then does the pill hide its bar, and it comes back the moment the 3-second lease lapses, focus leaves, the account
// changes or the channel goes. Commands run only for the snapshot the person saw, checked in the worker and again in the
// pill. Without Loop, or when it refuses, nothing here reaches the pill: it behaves exactly as without this file.
import { isLoopLiveOrigin } from '../../walks/guard.js';
import { PRODUCTION, STAGING } from '../flow.js';

const PROTO = 1;
export const LEASE_MS = 3000;
const DRAW_MAX = 256 * 1024;
const VARIANT_MAX = 64 * 1024;
const VARIANTS_MAX = 3;
/** After a refusal, or a host that isn't there or never finished the handshake, the channel isn't tried again for this long. */
const REFUSED_MS = 60_000;
const ABSENT_MS = 30_000;
/** A Loop that hasn't finished the handshake by then is let go. */
const HANDSHAKE_MS = 10_000;
const NONCE = /^[A-Za-z0-9_-]{22,64}$/;
const KINDS = new Set(['version', 'steer', 'keep', 'letGo']);

/**
 * The host Loop registers for the server the extension uses: production Loop's, staging Loop's, or, for a local stack,
 * the one an unsigned dev build of Loop registers.
 */
export function hostFor(issuer) {
  if (issuer === PRODUCTION) return 'style.impeccable.loop_live';
  if (issuer === STAGING) return 'style.impeccable.loop_live_staging';
  return 'style.impeccable.loop_live_dev';
}

const uuid = () => crypto.randomUUID();
const str = (v, max) => typeof v === 'string' && v.length <= max;
const bytes = (value) => new TextEncoder().encode(JSON.stringify(value)).length;

/**
 * Serves the channel. `ready()`: whether Live is the person's now (live/worker.js `liveState` is 'ready'). `start(tabId)`:
 * puts Live into the tab as the panel's Live button does (live/worker.js), resolving to the document it went into.
 * Returns `accountChanged()`, which the account worker calls on every sign-in, sign-out and change of server.
 */
export function serveLoop({ session, chosen, issuer, ready, start, now = () => Date.now() }) {
  // A browser without windows or native messaging (Firefox's build, a test's stub) has no Loop to reach.
  if (!chrome.windows?.onFocusChanged || typeof chrome.runtime?.connectNative !== 'function') return null;

  /**
   * The channel: { port, n, issuer, phase: 'hello' | 'asserting' | 'asserted' | 'welcomed', rev, done }. `rev` numbers
   * every snapshot sent on this channel, so an `own` names exactly one; `done` holds the commands run on it.
   */
  let conn = null;
  let n = 0;
  /** While the account is changing (sign-in, sign-out, server), nothing connects or owns. */
  let suspended = 0;
  let quietUntil = 0;
  /** The focused window's local tab: { windowId, tabId, bounds }, or null; `focusGen` moves on every focus event. */
  let focus = null;
  let focusGen = 0;
  /** Whether a Chrome window has focus, whatever Loop's line holds: a hold is an exception to this, never a replacement. */
  let chromeFocused = true;
  /** The snapshot last sent for the focused tab: { tabId, docId, rev, selGen, pillRev, ... }. */
  let snap = null;
  /** Ownership: { ownerGen, tabId, docId, rev, until }, or null. */
  let owner = null;
  /** The draw in flight: { drawId, docId, selGen, tabId }. */
  let drawing = null;
  /**
   * While Loop's line has the keyboard (`holding`, a non-activating panel), Chrome losing focus to it isn't a blur: only
   * for that ownership, and only while the last focused Chrome window is the one it held.
   */
  let holding = null; // { ownerGen, windowId, until }: Loop resends holding with each heartbeat while it holds
  /** Keeps sent and not yet answered, by txId. */
  const keeps = new Map();

  const post = (message) => { try { conn?.port.postMessage(message); } catch { /* the channel went */ } };
  /** A message to the pill in exactly one document, under one ownership (its `ownerGen` always at the top). */
  const toPill = (tabId, docId, ownerGen, body) => chrome.tabs.sendMessage(tabId, { liveLoop: { ownerGen, ...body } }, { documentId: docId }).catch(() => undefined);

  function release() {
    holding = null;
    keeps.clear();
    if (!owner) return;
    const { tabId, docId, ownerGen } = owner;
    owner = null;
    if (drawing && conn) post({ type: 'cancel', drawId: drawing.drawId });
    drawing = null;
    void toPill(tabId, docId, ownerGen, { own: false });
  }

  function close(quiet = 0) {
    const was = conn;
    release();
    conn = null;
    drawing = null;
    keeps.clear();
    if (quiet) quietUntil = now() + quiet;
    try { was?.port.disconnect(); } catch { /* gone already */ }
  }

  function connect() {
    if (conn || suspended || now() < quietUntil) return;
    let port;
    const at = issuer();
    try { port = chrome.runtime.connectNative(hostFor(at)); } catch { quietUntil = now() + ABSENT_MS; return; }
    const mine = { port, n: ++n, issuer: at, phase: 'hello', rev: 0, done: new Map() };
    conn = mine;
    port.onDisconnect.addListener(() => {
      void chrome.runtime.lastError; // no Loop installed, or it went: read so Chrome doesn't log it
      if (conn !== mine) return;
      // A host that never welcomed us (not installed, or broken) isn't asked again for a while.
      close(mine.phase === 'welcomed' ? 0 : ABSENT_MS);
    });
    port.onMessage.addListener((message) => { if (conn === mine) void heard(mine, message); });
    setTimeout(() => { if (conn === mine && mine.phase !== 'welcomed') close(ABSENT_MS); }, HANDSHAKE_MS).unref?.();
    post({ type: 'hello', protoMin: PROTO, protoMax: PROTO });
  }

  const sendFocus = () => { if (conn?.phase === 'welcomed' && focus) post({ type: 'focus', windowBounds: focus.bounds }); };
  function sendState() {
    if (conn?.phase !== 'welcomed' || !focus || snap?.tabId !== focus.tabId) return;
    snap.rev = ++conn.rev;
    const { origin, tabId, docId, rev, selGen, tabLabel, mode, pick, versions, shownVariantId } = snap;
    const ownerGen = owner?.tabId === tabId && owner.docId === docId ? owner.ownerGen : null;
    post({
      type: 'state', conn: conn.n, origin, tabId, docId, selGen, rev, ownerGen, tabLabel, mode, ...(pick ? { pick } : {}),
      // Drawing only while the designer works: once its versions are in, the line shows them, not a draw.
      ...(drawing && drawing.docId === docId && !drawing.done ? { drawing: { drawId: drawing.drawId, engine: 'designer' } } : {}),
      versions, ...(shownVariantId ? { shownVariantId } : {}), noteOn: false, engine: 'designer', designerConnected: true,
      capabilities: { instant: false, voice: false, designer: true, notes: false },
    });
  }

  /** Whether the tab is still Loop's to command: welcomed, an unexpired lease on the focused tab's same document. */
  const owns = (tabId, docId) => Boolean(conn?.phase === 'welcomed' && owner && owner.until > now() && owner.tabId === tabId
    && owner.docId === docId && focus?.tabId === tabId && conn.issuer === issuer() && (chromeFocused || heldNow()));

  async function heard(mine, m) {
    if (!m || typeof m !== 'object') return;
    if (m.type === 'refuse') { close(REFUSED_MS); return; }
    // The handshake, in order: one challenge, our assertion, then the welcome. Anything out of order ends the channel.
    if (m.type === 'challenge') {
      if (mine.phase !== 'hello' || !str(m.nonce, 64) || !NONCE.test(m.nonce)) { close(REFUSED_MS); return; }
      mine.phase = 'asserting';
      const response = await session.live('/live/loop-assertion', { nonce: m.nonce }).catch(() => null);
      const assertion = response?.ok ? (await response.json().catch(() => null))?.assertion : null;
      if (conn !== mine) return;
      if (!str(assertion, 4096) || mine.issuer !== issuer()) { close(REFUSED_MS); return; }
      mine.phase = 'asserted';
      post({ type: 'assertion', assertion, nonce: m.nonce });
      return;
    }
    if (m.type === 'welcome') {
      if (mine.phase !== 'asserted' || m.proto !== PROTO) { close(REFUSED_MS); return; }
      mine.phase = 'welcomed';
      sendFocus();
      sendState();
      return;
    }
    if (mine.phase !== 'welcomed') { close(REFUSED_MS); return; }
    if (m.type === 'own') {
      // Only for a snapshot this channel sent, of the tab that's focused now.
      if (!Number.isInteger(m.ownerGen) || !focus || !snap || snap.tabId !== focus.tabId || m.rev !== snap.rev) return;
      if (suspended || !chromeFocused) return;
      // The same ownership again changes nothing; a new one replaces the last, whose draw is cancelled.
      if (owner?.ownerGen === m.ownerGen && owner.docId === snap.docId) return;
      if (drawing) { post({ type: 'cancel', drawId: drawing.drawId }); drawing = null; }
      const { tabId, docId } = snap;
      const ownerGen = m.ownerGen;
      const mineOwner = { ownerGen, tabId, docId, until: now() + LEASE_MS };
      owner = mineOwner;
      // The pill counts its reports afresh under each ownership.
      snap.pillRev = 0;
      // Live goes into the tab now, as the panel's Live button would put it there, and only into that document.
      const into = await start(tabId, docId).catch(() => null);
      if (conn !== mine || owner !== mineOwner) return;
      if (into !== docId || !owns(tabId, docId)) { release(); return; }
      const took = await toPill(tabId, docId, ownerGen, { own: true, until: LEASE_MS });
      if (conn === mine && owner === mineOwner && took?.ok !== true) release();
      return;
    }
    if (m.type === 'holding') {
      if (owner && m.ownerGen === owner.ownerGen && focus) holding = { ownerGen: m.ownerGen, windowId: focus.windowId, until: now() + LEASE_MS };
      return;
    }
    if (m.type === 'released') {
      if (holding && m.ownerGen === holding.ownerGen) { holding = null; recheck(); }
      return;
    }
    if (m.type === 'showing') {
      // An ownership past its deadline is over, heartbeat or not: never renewed back to life.
      if (owner && owner.until <= now()) { release(); return; }
      if (owner && m.ownerGen === owner.ownerGen && focus?.tabId === owner.tabId) {
        const mineOwner = owner;
        owner.until = now() + LEASE_MS;
        // A pill that has let go (its own clock ran out, it closed) refuses: then the worker lets go too.
        const renewed = await toPill(owner.tabId, owner.docId, owner.ownerGen, { renew: true, until: LEASE_MS });
        if (owner === mineOwner && renewed?.ok !== true) release();
      }
      return;
    }
    if (m.type === 'cmd') { const outcome = await command(mine, m); if (conn === mine) post({ type: 'ack', cmdId: m.cmdId, outcome }); return; }
    if (m.type === 'versions') {
      const at = drawing;
      if (!at || m.drawId !== at.drawId || !owns(at.tabId, at.docId) || snap?.selGen !== at.selGen) return;
      const variants = Array.isArray(m.variants) ? m.variants.slice(0, VARIANTS_MAX) : [];
      const ok = variants.filter((v) => str(v?.id, 64) && Number.isInteger(v.n) && str(v.html, VARIANT_MAX) && (v.css === undefined || str(v.css, VARIANT_MAX)));
      if (!ok.length) return;
      // The draw is done: the next state says so (no drawing), with the versions the pill reports.
      at.done = true;
      await toPill(at.tabId, at.docId, owner.ownerGen, { versions: { drawId: at.drawId, variants: ok.map(({ id, n: vn, html, css }) => ({ id, n: vn, html, css: css ?? '' })) } });
      sendState();
      return;
    }
    if (m.type === 'drawRefused') {
      const at = drawing;
      if (at && m.drawId === at.drawId && owns(at.tabId, at.docId)) { drawing = null; sendState(); await toPill(at.tabId, at.docId, owner.ownerGen, { drawRefused: { drawId: m.drawId } }); }
      return;
    }
    if (m.type === 'keepAck') {
      const kept = keeps.get(m.txId);
      if (!kept || !['sent', 'applied', 'refused'].includes(m.outcome)) return;
      if (m.outcome !== 'sent') keeps.delete(m.txId);
      // Only to the ownership and draw it was sent under: a Keep of another ownership says nothing to this one.
      if (owns(kept.tabId, kept.docId) && owner.ownerGen === kept.ownerGen) await toPill(kept.tabId, kept.docId, owner.ownerGen, { keepAck: { txId: m.txId, drawId: kept.drawId, outcome: m.outcome } });
    }
  }

  /** One command from Loop: run once per cmdId on this channel, only for what the person saw, checked again after. */
  function command(mine, m) {
    if (!str(m.cmdId, 64) || !KINDS.has(m.kind)) return Promise.resolve('refused');
    // Reserved before anything waits: a copy arriving meanwhile gets the same outcome, and runs nothing.
    if (mine.done.has(m.cmdId)) return mine.done.get(m.cmdId).run;
    // At most 200 remembered: settled ones are forgotten first; with 200 still running, a new one is refused.
    if (mine.done.size >= 200) {
      const settled = [...mine.done].find(([, entry]) => entry.settled);
      if (!settled) return Promise.resolve('refused');
      mine.done.delete(settled[0]);
    }
    const entry = { settled: false, run: null };
    entry.run = (async () => {
      if (!owner || m.ownerGen !== owner.ownerGen || !snap) return 'refused';
      const mineOwner = owner;
      const { tabId, docId, ownerGen } = owner;
      if (!owns(tabId, docId) || snap.docId !== docId || m.docId !== docId || m.selGen !== snap.selGen) return 'stale';
      if (m.kind === 'keep' && m.rev !== snap.rev) return 'stale';
      // Keep is for the draw on view now: the pill checks it is still that one.
      const drawId = drawing?.docId === docId ? drawing.drawId : null;
      if (m.kind === 'keep' && !drawId) return 'stale';
      const cmd = { kind: m.kind, ...(m.kind === 'version' || m.kind === 'keep' ? { variantId: String(m.variantId ?? '') } : {}), ...(m.kind === 'steer' ? { text: String(m.text ?? '').slice(0, 2000) } : {}), ...(m.kind === 'keep' ? { drawId } : {}) };
      const answer = await toPill(tabId, docId, ownerGen, { cmd, selGen: m.selGen });
      // Still Loop's, on this channel, under this ownership, for the same document: else nothing it did is claimed.
      if (conn !== mine || owner !== mineOwner || !owns(tabId, docId)) return 'stale';
      const outcome = ['done', 'stale', 'refused'].includes(answer?.outcome) ? answer.outcome : 'refused';
      // Keep goes to the designer once the person's Keep is acknowledged: one transaction, for the draw it was asked for.
      if (outcome === 'done' && m.kind === 'keep') {
        if (drawing?.drawId !== drawId || answer.drawId !== drawId) return 'stale';
        const txId = uuid();
        keeps.set(txId, { tabId, docId, ownerGen, drawId });
        queueMicrotask(() => { if (conn === mine) post({ type: 'keep', txId, drawId, variantId: cmd.variantId }); });
      }
      return outcome;
    })().finally(() => { entry.settled = true; });
    mine.done.set(m.cmdId, entry);
    return entry.run;
  }

  /** The pill's own messages, only from the document Loop owns, under the current ownership. */
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    const m = message?.liveLoop;
    if (!m || sender?.id !== chrome.runtime.id || sender.frameId !== 0 || !Number.isInteger(sender.tab?.id) || !isLoopLiveOrigin(sender.url ?? '')) return false;
    const tabId = sender.tab.id;
    const docId = sender.documentId;
    if (!owns(tabId, docId) || m.ownerGen !== owner.ownerGen) { reply({ ok: false }); return false; }
    if (m.state) {
      const s = m.state;
      // A pill's reports only move forward.
      if (!Number.isInteger(s.rev) || (snap?.docId === docId && s.rev <= (snap.pillRev ?? 0))) { reply({ ok: false }); return false; }
      snap = { ...stateOf(s, tabId, docId, sender.tab.title, sender.url), pillRev: s.rev };
      sendState();
      reply({ ok: true });
      return false;
    }
    if (m.draw) {
      const d = m.draw;
      const draw = { type: 'draw', txId: uuid(), drawId: uuid(), docId, selGen: snap.selGen, origin: new URL(sender.url).origin, element: d.element, steer: d.steer == null ? null : String(d.steer).slice(0, 2000) };
      if (bytes(draw) > DRAW_MAX) { reply({ ok: false, why: 'too-big' }); return false; }
      if (drawing) post({ type: 'cancel', drawId: drawing.drawId });
      drawing = { drawId: draw.drawId, docId, selGen: snap.selGen, tabId };
      post(draw);
      sendState();
      reply({ ok: true, drawId: draw.drawId });
      return false;
    }
    if (m.cancel) {
      if (drawing && m.cancel === drawing.drawId) { post({ type: 'cancel', drawId: drawing.drawId }); drawing = null; sendState(); }
      reply({ ok: true });
      return false;
    }
    // The pill closed (Esc to the end): Loop's ownership ends with it.
    if (m.closed) { release(); sendState(); reply({ ok: true }); return false; }
    reply({ ok: false });
    return false;
  });

  /** A pill's state, cut to what Loop's line shows. */
  function stateOf(s, tabId, docId, title, url) {
    return {
      // scheme://host[:port], default port dropped, host lowercase, IPv6 in brackets: as designer.sock names it.
      origin: new URL(url).origin, tabId, docId, selGen: Number.isInteger(s.selGen) ? s.selGen : 0, tabLabel: String(title ?? '').slice(0, 200), mode: 'pick',
      pick: s.pick ? { name: String(s.pick.name ?? '').slice(0, 120), ...(s.pick.source ? { source: String(s.pick.source).slice(0, 300) } : {}), ...(s.pick.rect ? { rect: s.pick.rect } : {}) } : null,
      versions: Array.isArray(s.versions) ? s.versions.slice(0, VARIANTS_MAX).map((v) => ({ id: String(v.id).slice(0, 64), n: Number(v.n) })) : [],
      shownVariantId: s.shownVariantId ? String(s.shownVariantId).slice(0, 64) : null,
    };
  }

  /** Where focus is: the focused window's active tab, when it's the person's own app on loopback and Live is theirs. */
  async function check() {
    const gen = ++focusGen;
    const stale = () => gen !== focusGen;
    await chosen;
    if (suspended) return;
    if (conn && conn.issuer !== issuer()) close();
    const win = await chrome.windows.getLastFocused({ populate: false }).catch(() => null);
    // Loop's line holding this window counts as the window still having focus.
    const held = heldNow() && win?.id === holding.windowId;
    const [tab] = win?.focused || held ? await chrome.tabs.query({ active: true, windowId: win.id }).catch(() => []) : [];
    const local = Boolean(tab && isLoopLiveOrigin(tab.url ?? ''));
    const eligible = local && (await ready().catch(() => false));
    const frame = eligible ? await chrome.webNavigation.getFrame({ tabId: tab.id, frameId: 0 }).catch(() => null) : null;
    if (stale() || suspended) return;
    // Live no longer the person's (signed out, no Pro, not offered): the channel goes with it.
    if (local && !eligible) { blur(); close(); return; }
    if (!eligible || !frame?.documentId) { blur(); return; }
    const next = { windowId: win.id, tabId: tab.id, bounds: { left: win.left, top: win.top, width: win.width, height: win.height } };
    const was = focus;
    focus = next;
    if (owner && (owner.tabId !== next.tabId || owner.docId !== frame.documentId)) release();
    if (snap?.tabId !== next.tabId || snap.docId !== frame.documentId) {
      // The page as it is: an open pill's own state (it answers without being owned), else nothing picked yet.
      const s = await toPill(next.tabId, frame.documentId, null, { report: true });
      if (stale() || suspended) return;
      snap = { ...stateOf(s?.state ?? {}, next.tabId, frame.documentId, tab.title, tab.url), pillRev: 0 };
    }
    connect();
    if (!was || was.tabId !== next.tabId || JSON.stringify(was.bounds) !== JSON.stringify(next.bounds)) sendFocus();
    sendState();
  }

  function blur() {
    const was = focus;
    focus = null;
    if (was && conn?.phase === 'welcomed') post({ type: 'blur' });
    release();
  }

  // Coalesced: a burst of tab and window events is one check.
  let pending = null;
  const recheck = () => { focusGen++; clearTimeout(pending); pending = setTimeout(() => { void check(); }, 50); };
  /** Loop's line holds this ownership now: said by Loop within the last lease, in the window it was in. */
  const heldNow = () => Boolean(holding && owner?.ownerGen === holding.ownerGen && holding.until > now() && focus?.windowId === holding.windowId);
  /** Focus moved: nothing is Loop's to command until a check says where it is now. */
  function lose() {
    if (focus && conn?.phase === 'welcomed') post({ type: 'blur' });
    release(); focus = null; snap = null;
  }
  chrome.windows.onFocusChanged.addListener((windowId) => {
    chromeFocused = windowId !== chrome.windows.WINDOW_ID_NONE;
    if (windowId === chrome.windows.WINDOW_ID_NONE) {
      // Focus went to Loop's own line, which said within the last lease that it holds this ownership: no blur.
      if (heldNow()) return;
      // Chrome lost focus otherwise: at once, before any check can run.
      blur();
    } else if (windowId !== focus?.windowId) lose();
    recheck();
  });
  chrome.windows.onBoundsChanged?.addListener(recheck);
  chrome.tabs.onActivated.addListener(() => { lose(); recheck(); });
  chrome.tabs.onUpdated.addListener((tabId, change, tab) => {
    // Another tab: only an active one that moved or loaded can become the person's own app now.
    if (tabId !== focus?.tabId) { if (tab?.active && (change.url || change.status === 'complete')) recheck(); return; }
    if (change.url || change.status === 'loading') lose();
    recheck();
  });
  // The lease: Loop renews it every second while it shows this snapshot; past 3 s the pill has its bar again. A hold
  // Loop stopped saying ends too: then Chrome not having focus is a blur.
  setInterval(() => {
    const held = heldNow();
    if (owner && owner.until <= now()) release();
    // A hold that ended (lapsed, or with the ownership) while Chrome had no focus: that was a blur all along.
    if (!heldNow() && (held || holding) && !chromeFocused) { holding = null; blur(); }
    else if (holding && holding.until <= now()) { holding = null; recheck(); }
  }, 500).unref?.();
  void check();

  return {
    check,
    /** Before the account changes: the channel goes, and nothing connects until the returned `done()`. */
    accountChanging() {
      suspended++;
      focusGen++;
      close();
      snap = null;
      let ended = false;
      return () => { if (ended) return; ended = true; suspended--; quietUntil = 0; recheck(); };
    },
    state: () => ({ connected: conn?.phase === 'welcomed', owner, focus }),
  };
}
