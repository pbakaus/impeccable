// Live via Loop (REN-2916; its alpha slice wins over CHANNEL.md for the alpha): the extension's end of the native-messaging channel to Impeccable Loop. While a window whose active tab is the
// person's own app on a loopback host has focus, and Live is theirs (Pro, offered, `live:generate`), the worker opens
// the channel and proves the account through our server; only then does Loop hear where the window is and what the page
// shows. Loop takes the tab over only where the person's own designer is bound (`own`, for one snapshot it was sent);
// only then does the pill hide its bar, and it comes back the moment the 3-second lease lapses, focus leaves, the account
// changes or the channel goes. Commands run only for the snapshot the person saw, checked in the worker and again in the
// pill. Without Loop, or when it refuses, nothing here reaches the pill: it behaves exactly as without this file.
import { isLoopLiveOrigin } from '../../walks/guard.js';
import { PRODUCTION, STAGING } from '../flow.js';
import { ABSENT_SEEN } from './worker.js';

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
const HASH = /^[0-9a-f]{64}$/;
const KINDS = new Set(['version', 'steer', 'keep', 'letGo', 'mode', 'engine', 'place', 'remove', 'compare', 'noteRead', 'transferred']);
const MODES = ['browse', 'pick', 'insert', 'remove', 'note'];
const ENGINES = ['designer', 'instant'];
const PLACES = ['before', 'after', 'inside'];
const ACTIONS = ['bolder', 'quieter', 'distill', 'polish', 'typeset', 'colorize', 'layout', 'delight', 'overdrive'];
/** A note's picture: at most this many bytes, read by Loop in chunks of at most NOTE_CHUNK. */
const NOTE_MAX = 20 * 1024 * 1024;
const NOTE_CHUNK = 512 * 1024;
/** How far the picked element may move while its picture is taken before the picture is dropped, in CSS pixels. */
const NOTE_STILL_PX = 2;

/**
 * The host Loop registers for the server the extension uses: production Loop's, staging Loop's, or, for a local stack,
 * the one an unsigned dev build of Loop registers.
 */
export function hostFor(issuer) {
  if (issuer === PRODUCTION) return 'style.impeccable.loop_live';
  if (issuer === STAGING) return 'style.impeccable.loop_live_staging';
  return 'style.impeccable.loop_live_dev';
}
/** Which Loop each host belongs to, as the pill names it. */
const LOOPS = { 'style.impeccable.loop_live': 'production', 'style.impeccable.loop_live_staging': 'staging', 'style.impeccable.loop_live_dev': 'local' };
/** How long a probed host has to say it isn't there: Chrome answers a missing or forbidden one at once. */
const PROBE_MS = 300;
/** With a reason on show, the soonest a look at the app tries Loop again. */
const RETRY_MS = 5_000;

/**
 * The part of a screenshot (a `data:` PNG of the visible tab) under `rect`, in the CSS pixels of `viewport`:
 * `{ data, w, h }` as PNG bytes, or null when nothing of it is on screen.
 */
export async function cropShot(shot, rect, viewport) {
  const bitmap = await createImageBitmap(await (await fetch(shot)).blob());
  const scale = bitmap.width / viewport.w;
  // Only the part of the element on screen: one scrolled half out is cropped to its visible half.
  const left = Math.max(0, rect.x), top = Math.max(0, rect.y);
  const right = Math.min(viewport.w, rect.x + rect.w), bottom = Math.min(viewport.h, rect.y + rect.h);
  const x = Math.floor(left * scale), y = Math.floor(top * scale);
  const w = Math.min(bitmap.width - x, Math.ceil((right - left) * scale)), h = Math.min(bitmap.height - y, Math.ceil((bottom - top) * scale));
  if (w <= 0 || h <= 0) return null;
  const canvas = new OffscreenCanvas(w, h);
  canvas.getContext('2d').drawImage(bitmap, x, y, w, h, 0, 0, w, h);
  return { data: new Uint8Array(await (await canvas.convertToBlob({ type: 'image/png' })).arrayBuffer()), w, h };
}

const uuid = () => crypto.randomUUID();
const str = (v, max) => typeof v === 'string' && v.length <= max;
const bytes = (value) => new TextEncoder().encode(JSON.stringify(value)).length;

/**
 * Serves the channel. `live()`: whether Live is the person's now, as live/worker.js `liveState` says it ('ready', 'scope'
 * or null). `start(tabId, docId)`: puts Live into that document (live/worker.js), resolving to the document it went into.
 * Returns `accountChanged()`, which the account worker calls on every sign-in, sign-out and change of server.
 *
 * `notice({ tabId, docId }, why)` says in the page in front why Live stays quiet (REN-3110), each time that changes or
 * another page of the person's app comes to the front: `{ loop: 'absent', found? }` (no Loop for this server; `found`
 * names the Loop that is installed, asked only when `probe`, a build that can switch servers), `{ loop: 'closed' }`
 * (installed, not running), `{ loop: 'account' | 'update' }` (Loop's refusal: it never takes the page then, so its line
 * can't say it), `{ loop: 'scope' }` (the sign-in lacks Live's scope), `{ designer: 'none', origin }` (Loop's word: no
 * designer bound for the page, so its line never shows), or null. A designer waiting for Use is on Loop's own line.
 * While a `loop` reason stands, a look at the app tries again after RETRY_MS rather than the whole back-off: the person
 * may have just fixed it.
 */
/** Check, as the side panel runs it (background/service-worker.js `checkTab`), in the same worker. */
const checkTabPick = (tabId, options) => globalThis.impeccableLooks?.check?.(tabId, options) ?? { ok: false, why: 'page' };
const clearTabPick = (tabId, turn) => globalThis.impeccableLooks?.clearCheck?.(tabId, turn);
const turnOfTab = (tabId) => globalThis.impeccableLooks?.checkTurn?.(tabId) ?? 0;

export function serveLoop({ session, chosen, issuer, live, start, notice = () => {}, probe = false, now = () => Date.now(), crop = cropShot, checkPick = checkTabPick, clearPick = clearTabPick, checkTurn = turnOfTab }) {
  // A browser without windows or native messaging (Firefox's build, a test's stub) has no Loop to reach.
  if (!chrome.windows?.onFocusChanged || typeof chrome.runtime?.connectNative !== 'function') return null;

  /**
   * The channel: { port, n, issuer, phase: 'hello' | 'asserting' | 'asserted' | 'welcomed', rev, done }. `rev` numbers
   * every snapshot sent on this channel, so an `own` names exactly one; `done` holds the commands run on it.
   */
  let conn = null;
  let n = 0;
  /** While the account is changing (sign-in, sign-out, server), nothing connects or owns; `accountGen` fences in-flight checks. */
  let suspended = 0;
  let accountGen = 0;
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
  /** The draw in flight: { drawId, docId, selGen, tabId, done? }. */
  let drawing = null;
  /** Completed designer draws kept by docId across blur/refocus so Keep still works until superseded or closed. */
  const completedDraws = new Map();
  /** Tabs whose ownership paused on blur/lease so a later disconnect or account change still tears them down. */
  const paused = new Map();
  /** The engine Loop's line chose for the next draw, and the note being taken or held for Loop (its picture's bytes in `data`). */
  let engine = 'designer';
  let note = null;
  /**
   * While Loop's line has the keyboard (`holding`, a non-activating panel), Chrome losing focus to it isn't a blur: only
   * for that ownership, and only while the last focused Chrome window is the one it held.
   */
  let holding = null; // { ownerGen, windowId, until }: Loop resends holding with each heartbeat while it holds
  /** The pick check Live started under this ownership, { tabId, turn }, so letting go clears it alone. */
  let checked = null;
  /** Keeps sent and not yet answered, by txId. */
  const keeps = new Map();
  /**
   * Why Live stays quiet, as last said; the page of the person's app in front ({ tabId, docId }, while Live is theirs or
   * a sign-in away), where it is said; every page told a reason since the last clear, by document, so a clear reaches
   * the tabs behind too; and the Loop a probe found for a server, asked once per server.
   */
  let why = null;
  let front = null;
  const told = new Map();
  let probed = null; // { at, found }
  let tried = -Infinity;
  const send = (page, word) => { try { notice(page, word); } catch { /* the listener's own */ } };
  const tell = () => {
    if (!why) { for (const page of told.values()) send(page, null); told.clear(); return; }
    if (front) { told.set(front.docId, front); send(front, why); }
  };
  const say = (next) => { if (JSON.stringify(next) === JSON.stringify(why)) return; why = next; tell(); };

  const post = (message) => { try { conn?.port.postMessage(message); } catch { /* the channel went */ } };
  /** A message to the pill in exactly one document, under one ownership (its `ownerGen` always at the top). */
  const toPill = (tabId, docId, ownerGen, body) => chrome.tabs.sendMessage(tabId, { liveLoop: { ownerGen, ...body } }, { documentId: docId }).catch(() => undefined);

  function release(reason = 'close') {
    const soft = reason === 'blur' || reason === 'lease';
    holding = null;
    keeps.clear();
    note = null;
    if (!soft) engine = 'designer';
    // A pick's check ran in this ownership's tab: its quiet and marks leave the page with it, and a late answer is stale.
    if (checked) { void Promise.resolve(clearPick(checked.tabId, checked.turn)).catch(() => undefined); checked = null; }
    if (!owner) return;
    const { tabId, docId, ownerGen } = owner;
    owner = null;
    if (drawing && (!soft || !drawing.done)) {
      if (conn && !drawing.done) post({ type: 'cancel', drawId: drawing.drawId });
      drawing = null;
    }
    if (soft) paused.set(docId, { tabId, docId, ownerGen });
    else {
      paused.delete(docId);
      completedDraws.delete(docId);
    }
    void toPill(tabId, docId, ownerGen, { own: false, reason });
  }

  function close(quiet = 0) {
    const was = conn;
    release('close');
    for (const { tabId, docId, ownerGen } of paused.values()) void toPill(tabId, docId, ownerGen, { own: false, reason: 'close' });
    paused.clear();
    completedDraws.clear();
    conn = null;
    drawing = null;
    engine = 'designer';
    keeps.clear();
    // Loop's word on the designer holds only while its channel does.
    if (why?.designer) say(null);
    if (quiet) quietUntil = now() + quiet;
    try { was?.port.disconnect(); } catch { /* gone already */ }
  }

  function connect() {
    if (conn || suspended) return;
    // Within the back-off, only an active recoverable reason brings Loop a knock, at most once per RETRY_MS.
    if (now() < quietUntil && !(why?.loop && (why.loop !== 'absent' || why.found) && now() - tried >= RETRY_MS)) return;
    tried = now();
    let port;
    const at = issuer();
    try { port = chrome.runtime.connectNative(hostFor(at)); } catch { quietUntil = now() + ABSENT_MS; return; }
    const mine = { port, n: ++n, issuer: at, phase: 'hello', rev: 0, done: new Map() };
    conn = mine;
    port.onDisconnect.addListener(() => {
      // Read so Chrome doesn't log it, and said: Chrome names a host that isn't installed, and one that won't take us.
      const error = chrome.runtime.lastError?.message ?? '';
      if (conn !== mine) return;
      // A host that never welcomed us (not installed, or broken) isn't asked again for a while.
      const before = mine.phase === 'hello' && !mine.heard;
      close(mine.phase === 'welcomed' ? 0 : ABSENT_MS);
      if (!before) return;
      // Not installed; or installed and exited at once, which Loop's helper does when Loop isn't running.
      // Any other failure (forbidden, a helper that hangs) is nothing we can name a fix for: said by no one.
      if (/not found/i.test(error)) void absent(at);
      else if (/exited/i.test(error)) say({ loop: 'closed' });
    });
    port.onMessage.addListener((message) => { if (conn === mine) { mine.heard = true; void heard(mine, message); } });
    setTimeout(() => { if (conn === mine && mine.phase !== 'welcomed') close(ABSENT_MS); }, HANDSHAKE_MS).unref?.();
    // keepEcho: a removal's or an apply's keep names the press it answers (cmdId, docId, selGen), so Loop may require it.
    // pickHashV2: supports length-prefixed UTF-8 pick hashing when Loop acknowledges it in welcome.capabilities.
    post({ type: 'hello', protoMin: PROTO, protoMax: PROTO, capabilities: ['keepEcho', 'pickHashV2'] });
  }

  /** Cached platform check: Loop is macOS-only, so non-macOS browsers never suggest installing it. */
  let platform = null;
  async function nonMac() {
    if (platform !== null) return platform !== 'mac';
    if (typeof chrome.runtime?.getPlatformInfo !== 'function') return false;
    try {
      const info = await new Promise((resolve) => {
        let settled = false;
        const done = (v) => { if (!settled) { settled = true; resolve(v); } };
        const maybe = chrome.runtime.getPlatformInfo(done);
        if (maybe && typeof maybe.then === 'function') maybe.then(done, () => done(null));
      });
      if (typeof info?.os === 'string') platform = info.os;
      return platform !== null && platform !== 'mac';
    } catch {
      return false;
    }
  }
  const absentSeen = async () => Boolean((await chrome.storage?.local?.get(ABSENT_SEEN).catch(() => ({})))?.[ABSENT_SEEN]);

  /** No Loop for server `at`: said only when confirmed absent on macOS and not already shown, or when another server's Loop is found. */
  async function absent(at) {
    const gen = accountGen;
    const stale = () => Boolean(conn || suspended || accountGen !== gen || issuer() !== at);
    if (probe && probed?.at !== at) probed = { at, found: await installed(hostFor(at)) };
    if (stale()) return;
    const found = probe ? probed?.found : null;
    if (found) { say({ loop: 'absent', found }); return; }
    if (await nonMac() || await absentSeen()) return;
    if (stale()) return;
    const hasLoop = typeof session.loopInstalled === 'function' ? await session.loopInstalled().catch(() => null) : null;
    if (stale()) return;
    if (hasLoop !== false) { if (why?.loop === 'absent' && !why.found) say(null); return; }
    say({ loop: 'absent' });
  }

  /**
   * The Loop installed for another server, if one is: each other host is opened and let go at once, with nothing said
   * on it. Chrome answers a host that isn't there, or won't take us, without starting anything.
   */
  async function installed(ours) {
    for (const host of Object.keys(LOOPS)) {
      if (host === ours) continue;
      const there = await new Promise((resolve) => {
        let port;
        try { port = chrome.runtime.connectNative(host); } catch { resolve(false); return; }
        const timer = setTimeout(() => { try { port.disconnect(); } catch { /* gone */ } resolve(true); }, PROBE_MS);
        port.onDisconnect.addListener(() => {
          clearTimeout(timer);
          const error = chrome.runtime.lastError?.message ?? '';
          resolve(!/not found|forbidden/i.test(error));
        });
      });
      if (there) return LOOPS[host];
    }
    return null;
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
      ...(drawing && drawing.docId === docId && !drawing.done ? { drawing: { drawId: drawing.drawId, engine: 'designer' } } : snap.working ? { drawing: { drawId: snap.working, engine: 'instant' } } : {}),
      // No note is `false`, never null: every Loop to date reads noteOn as a plain Bool, and a null fails its whole state.
      versions, ...(shownVariantId ? { shownVariantId } : {}), noteOn: note && note.docId === docId ? noteOf(note) : false, engine: snap.engine ?? engine,
      ...(snap.drewWith ? { drewWith: snap.drewWith } : {}), ...(snap.action ? { action: snap.action } : {}),
      ...(snap.canCompare ? { canCompare: true } : {}), ...(snap.comparing ? { comparing: true } : {}),
      designerConnected: true,
      capabilities: { instant: true, voice: true, designer: true, notes: true },
    });
  }

  /** Whether the tab is still Loop's to command: welcomed, an unexpired lease on the focused tab's same document. */
  const owns = (tabId, docId) => Boolean(conn?.phase === 'welcomed' && owner && owner.until > now() && owner.tabId === tabId
    && owner.docId === docId && focus?.tabId === tabId && conn.issuer === issuer() && (chromeFocused || heldNow()));

  async function heard(mine, m) {
    if (!m || typeof m !== 'object') return;
    // Loop's account isn't this one, or Loop is older than this channel: said. Anything else is ours to fix, quietly.
    if (m.type === 'refuse') { close(REFUSED_MS); if (m.reason === 'account' || m.reason === 'update') say({ loop: m.reason }); return; }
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
      mine.pickHashV2 = Array.isArray(m.capabilities) && m.capabilities.includes('pickHashV2');
      say(null);
      sendFocus();
      sendState();
      return;
    }
    if (mine.phase !== 'welcomed') { close(REFUSED_MS); return; }
    // Loop's word on the designer for the page in front. With none bound its line never takes the page, so the pill says
    // it; one waiting for the person's Use is on Loop's line already, and so is a ready one.
    if (m.type === 'designer') {
      if (!str(m.origin, 300) || !['none', 'asking', 'ready'].includes(m.designer)) return;
      say(m.designer === 'none' ? { designer: 'none', origin: m.origin } : null);
      return;
    }
    if (m.type === 'own') {
      // Only for a snapshot this channel sent, of the tab that's focused now.
      if (!Number.isInteger(m.ownerGen) || !focus || !snap || snap.tabId !== focus.tabId || m.rev !== snap.rev) return;
      if (suspended || !chromeFocused) return;
      // The same ownership again changes nothing; a new one replaces the last, whose in-flight draw is cancelled.
      if (owner?.ownerGen === m.ownerGen && owner.docId === snap.docId) return;
      if (drawing && (!drawing.done || drawing.docId !== snap.docId || drawing.selGen !== snap.selGen)) {
        if (!drawing.done) post({ type: 'cancel', drawId: drawing.drawId });
        drawing = null;
      }
      const { tabId, docId } = snap;
      const ownerGen = m.ownerGen;
      const mineOwner = { ownerGen, tabId, docId, until: now() + LEASE_MS };
      owner = mineOwner;
      paused.delete(docId);
      // The pill counts its reports afresh under each ownership.
      snap.pillRev = 0;
      // Live goes into the tab now, and only into that document.
      const into = await start(tabId, docId).catch(() => null);
      if (conn !== mine || owner !== mineOwner) return;
      if (into !== docId || !owns(tabId, docId)) { release('close'); return; }
      const took = await toPill(tabId, docId, ownerGen, { own: true, until: LEASE_MS, ...(mine.pickHashV2 ? { hashV2: true } : {}) });
      if (conn === mine && owner === mineOwner && took?.ok !== true) release('close');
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
      if (owner && owner.until <= now()) { release('lease'); return; }
      if (owner && m.ownerGen === owner.ownerGen && focus?.tabId === owner.tabId) {
        const mineOwner = owner;
        owner.until = now() + LEASE_MS;
        // A pill that has let go (its own clock ran out, it closed) refuses: then the worker lets go too.
        const renewed = await toPill(owner.tabId, owner.docId, owner.ownerGen, { renew: true, until: LEASE_MS });
        if (owner === mineOwner && renewed?.ok !== true) release('lease');
      }
      return;
    }
    if (m.type === 'cmd') {
      const outcome = await command(mine, m);
      if (conn === mine) post(typeof outcome === 'object' ? outcome : { type: 'ack', cmdId: m.cmdId, outcome });
      return;
    }
    if (m.type === 'versions') {
      const at = drawing;
      if (!at || m.drawId !== at.drawId || !owns(at.tabId, at.docId) || snap?.selGen !== at.selGen) return;
      const variants = Array.isArray(m.variants) ? m.variants.slice(0, VARIANTS_MAX) : [];
      const ok = variants.filter((v) => str(v?.id, 64) && Number.isInteger(v.n) && typeof v.html === 'string' && (v.css === undefined || typeof v.css === 'string') && bytes({ html: v.html, css: v.css ?? '' }) <= VARIANT_MAX);
      if (!ok.length) return;
      // The draw is done: the next state says so (no drawing), with the versions the pill reports.
      at.done = true;
      completedDraws.set(at.docId, at);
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
      if (owns(kept.tabId, kept.docId) && owner.ownerGen === kept.ownerGen) await toPill(kept.tabId, kept.docId, owner.ownerGen, { keepAck: { txId: m.txId, drawId: kept.drawId, ...(kept.op ? { op: kept.op } : {}), ...(kept.selGen !== undefined ? { selGen: kept.selGen } : {}), ...(kept.variantId ? { variantId: kept.variantId } : {}), outcome: m.outcome } });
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
      const completed = completedDraws.get(docId);
      const drawId = drawing?.docId === docId ? drawing.drawId : completed?.selGen === snap.selGen ? completed.drawId : null;
      const keepEngine = snap.drewWith ?? snap.engine ?? engine;
      if (m.kind === 'keep' && !drawId && keepEngine !== 'instant') return 'stale';
      // The note's picture is the worker's alone: read, or let go once Loop has sent it.
      if (m.kind === 'noteRead') return noteChunk(m);
      if (m.kind === 'transferred') {
        if (!note || m.noteId !== note.noteId) return 'stale';
        note = null; sendState();
        return 'done';
      }
      if ((m.kind === 'mode' && !MODES.includes(m.mode)) || (m.kind === 'engine' && !ENGINES.includes(m.engine)) || (m.kind === 'place' && !PLACES.includes(m.place))
        || (m.kind === 'steer' && m.action != null && !ACTIONS.includes(m.action))) return 'refused';
      if (m.kind === 'remove' && m.rev !== snap.rev) return 'stale';
      const cmd = { kind: m.kind, ...(m.kind === 'version' || m.kind === 'keep' ? { variantId: String(m.variantId ?? '') } : {}),
        ...(m.kind === 'steer' ? { text: String(m.text ?? '').slice(0, 2000), ...(m.action ? { action: m.action } : {}) } : {}),
        ...(m.kind === 'keep' ? { drawId } : {}),
        ...(m.kind === 'mode' ? { mode: m.mode } : {}), ...(m.kind === 'engine' ? { engine: m.engine } : {}), ...(m.kind === 'place' ? { place: m.place } : {}) };
      if (m.kind === 'mode') {
        // A new mode drops the pick: the draw and the note go with it.
        if (drawing) { if (!drawing.done) post({ type: 'cancel', drawId: drawing.drawId }); drawing = null; }
        completedDraws.delete(docId);
        note = null;
      }
      if (m.kind === 'letGo') completedDraws.delete(docId);
      const answer = await toPill(tabId, docId, ownerGen, { cmd, selGen: m.selGen });
      // Still Loop's, on this channel, under this ownership, for the same document: else nothing it did is claimed.
      if (conn !== mine || owner !== mineOwner || !owns(tabId, docId)) return 'stale';
      const outcome = ['done', 'stale', 'refused'].includes(answer?.outcome) ? answer.outcome : 'refused';
      if (outcome === 'done' && m.kind === 'engine') { engine = m.engine; if (snap) snap.engine = m.engine; sendState(); }
      // A removal is a Keep transaction of its own (CHANNEL.md): the element as it leaves, and where it is in the source.
      if (outcome === 'done' && m.kind === 'remove') {
        const element = answer.element;
        if (!element || typeof element.html !== 'string' || !HASH.test(answer.hash ?? '') || bytes(element) > DRAW_MAX) return 'refused';
        const txId = uuid();
        keeps.set(txId, { tabId, docId, ownerGen, drawId: null, op: 'remove', selGen: snap.selGen });
        const source = snap.pick?.source ?? null;
        // It names the press it answers (cmdId, docId, selGen) and the pick's hash, so Loop ties it to that press and those bytes.
        queueMicrotask(() => { if (conn === mine) post({ type: 'keep', txId, op: 'remove', cmdId: m.cmdId, docId, selGen: m.selGen, hash: answer.hash, drawId: null, variantId: null, element: { name: String(element.name ?? '').slice(0, 120), html: element.html, css: String(element.css ?? '') }, source }); });
      }
      // Keep goes to the designer once the person's Keep is acknowledged: one transaction, for the draw it was asked for.
      // Instant's version is the designer's to write (op apply): the version itself and the element it replaces, as it
      // was, both capped together as a draw is.
      if (outcome === 'done' && m.kind === 'keep' && keepEngine === 'instant') {
        const { element, original } = answer;
        const txId = uuid();
        const shape = (e) => e && { name: String(e.name ?? '').slice(0, 120), html: String(e.html ?? ''), css: String(e.css ?? '') };
        const keep = { type: 'keep', txId, op: 'apply', cmdId: m.cmdId, docId, selGen: m.selGen, hash: answer.hash, drawId: null, variantId: cmd.variantId, element: shape(element), original: shape(original), source: snap.pick?.source ?? null };
        if (!element || !original || !HASH.test(answer.hash ?? '') || bytes(keep) > DRAW_MAX) return 'refused';
        keeps.set(txId, { tabId, docId, ownerGen, drawId: null, op: 'apply', selGen: m.selGen, variantId: cmd.variantId });
        queueMicrotask(() => { if (conn === mine) post(keep); });
        return outcome;
      }
      if (outcome === 'done' && m.kind === 'keep') {
        const nowCompleted = completedDraws.get(docId);
        const nowDrawId = drawing?.docId === docId ? drawing.drawId : nowCompleted?.selGen === snap.selGen ? nowCompleted.drawId : null;
        if (nowDrawId !== drawId || answer.drawId !== drawId) return 'stale';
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
      if (snap.engine) engine = snap.engine;
      const prevDraw = completedDraws.get(docId);
      if (prevDraw && prevDraw.selGen !== snap.selGen) completedDraws.delete(docId);
      if (drawing && drawing.docId === docId && drawing.done && drawing.selGen !== snap.selGen) drawing = null;
      // In note mode, a new pick takes its picture; leaving note mode or the pick lets the note go.
      const forNote = snap.mode === 'note' && snap.pick?.rect;
      if (!forNote) note = null;
      sendState();
      if (forNote && (!note || note.docId !== docId || note.selGen !== snap.selGen)) void takeNote(tabId, docId);
      reply({ ok: true });
      return false;
    }
    if (m.draw) {
      const d = m.draw;
      const draw = { type: 'draw', txId: uuid(), drawId: uuid(), docId, selGen: snap.selGen, origin: new URL(sender.url).origin, element: d.element, steer: d.steer == null ? null : String(d.steer).slice(0, 2000),
        ...(ACTIONS.includes(d.action) ? { action: d.action } : {}),
        // In insert mode the designer draws a new element at the place, not a restyle of the pick.
        ...(snap.mode === 'insert' && snap.pick?.place ? { insert: { place: snap.pick.place } } : {}) };
      if (bytes(draw) > DRAW_MAX) { reply({ ok: false, why: 'too-big' }); return false; }
      if (drawing && !drawing.done) post({ type: 'cancel', drawId: drawing.drawId });
      completedDraws.delete(docId);
      drawing = { drawId: draw.drawId, docId, selGen: snap.selGen, tabId };
      post(draw);
      sendState();
      reply({ ok: true, drawId: draw.drawId });
      return false;
    }
    if (m.cancel) {
      if (drawing && m.cancel === drawing.drawId) { if (!drawing.done) post({ type: 'cancel', drawId: drawing.drawId }); drawing = null; sendState(); }
      if (completedDraws.get(docId)?.drawId === m.cancel) completedDraws.delete(docId);
      reply({ ok: true });
      return false;
    }
    if (m.keep) {
      const k = m.keep;
      if (!snap || snap.docId !== docId || k.selGen !== snap.selGen) { reply({ ok: false, outcome: 'stale' }); return false; }
      const shape = (e) => e && typeof e.html === 'string' && { name: String(e.name ?? '').slice(0, 120), html: e.html, css: String(e.css ?? '') };
      if (k.op === 'remove') {
        const element = shape(k.element);
        if (!element || !HASH.test(k.hash ?? '') || bytes(element) > DRAW_MAX) { reply({ ok: false, outcome: 'refused' }); return false; }
        const txId = uuid();
        keeps.set(txId, { tabId, docId, ownerGen: owner.ownerGen, drawId: null, op: 'remove', selGen: snap.selGen });
        post({ type: 'keep', txId, op: 'remove', cmdId: uuid(), docId, selGen: snap.selGen, hash: k.hash, drawId: null, variantId: null, element, source: snap.pick?.source ?? null });
        reply({ ok: true, txId });
        return false;
      }
      if (k.op === 'apply') {
        const element = shape(k.element);
        const original = shape(k.original);
        if (!element || !original || !str(k.variantId, 64) || !HASH.test(k.hash ?? '')) { reply({ ok: false, outcome: 'refused' }); return false; }
        const txId = uuid();
        const keep = { type: 'keep', txId, op: 'apply', cmdId: uuid(), docId, selGen: snap.selGen, hash: k.hash, drawId: null, variantId: k.variantId, element, original, source: snap.pick?.source ?? null };
        if (bytes(keep) > DRAW_MAX) { reply({ ok: false, outcome: 'refused' }); return false; }
        keeps.set(txId, { tabId, docId, ownerGen: owner.ownerGen, drawId: null, op: 'apply', selGen: snap.selGen, variantId: k.variantId });
        post(keep);
        reply({ ok: true, txId });
        return false;
      }
      const nowCompleted = completedDraws.get(docId);
      const nowDrawId = drawing?.docId === docId ? drawing.drawId : nowCompleted?.selGen === snap.selGen ? nowCompleted.drawId : null;
      if (!nowDrawId || k.drawId !== nowDrawId || !str(k.variantId, 64)) { reply({ ok: false, outcome: 'stale' }); return false; }
      const txId = uuid();
      keeps.set(txId, { tabId, docId, ownerGen: owner.ownerGen, drawId: nowDrawId });
      post({ type: 'keep', txId, drawId: nowDrawId, variantId: k.variantId });
      reply({ ok: true, txId });
      return false;
    }
    // Check on the pick: the detector, align and optical, scoped to what the pill names on its own page.
    if (m.check) {
      const selector = typeof m.check.selector === 'string' ? m.check.selector.slice(0, 2000) : '';
      if (!selector) { reply({ ok: false, why: 'page' }); return false; }
      const running = checkPick(tabId, { selector });
      // The check takes its turn as it starts: read now, it names this check, so letting go clears only it.
      checked = { tabId, turn: checkTurn(tabId) };
      Promise.resolve(running).then((answer) => reply(answer ?? { ok: false, why: 'page' }), () => reply({ ok: false, why: 'page' }));
      return true;
    }
    // The pill closed (Esc to the end): Loop's ownership ends with it.
    if (m.closed) { release('close'); sendState(); reply({ ok: true }); return false; }
    reply({ ok: false });
    return false;
  });

  /** A rect of whole CSS pixels, or null. */
  function rectOf(r) {
    return r && ['x', 'y', 'w', 'h'].every((k) => Number.isFinite(r[k])) ? { x: Math.round(r.x), y: Math.round(r.y), w: Math.round(r.w), h: Math.round(r.h) } : null;
  }

  /** The note as Loop's state carries it: never its bytes. */
  function noteOf(n) {
    const { noteId, captureId, name, source, rect, picture } = n;
    return { noteId, captureId, name, ...(source ? { source } : {}), rect, picture: picture.state === 'ready' ? { state: 'ready', sha256: picture.sha256, bytes: picture.bytes, w: picture.w, h: picture.h } : { state: picture.state } };
  }

  /**
   * The picture of the element picked for a note: the visible tab, cropped to the element. Taken only while nothing
   * moves: the element's rect and the screen before and after must agree within NOTE_STILL_PX, under the same
   * selection, else the picture is expired and Loop asks for it again. A newer capture makes this one moot.
   */
  async function takeNote(tabId, docId) {
    const at = snap;
    if (!at?.pick?.rect || !at.viewport || !owner) return;
    const ownerGen = owner.ownerGen;
    const noteId = note && note.docId === docId && note.selGen === at.selGen ? note.noteId : uuid();
    const mineNote = { noteId, captureId: uuid(), tabId, docId, selGen: at.selGen, name: at.pick.name, source: at.pick.source, rect: at.pick.rect, picture: { state: 'taking' }, data: null };
    note = mineNote;
    sendState();
    const expire = () => { if (note === mineNote) { mineNote.picture = { state: 'expired' }; sendState(); } };
    const tab = await chrome.tabs.get(tabId).catch(() => null);
    const shot = tab ? await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' }).catch(() => null) : null;
    const after = (await toPill(tabId, docId, ownerGen, { report: true }))?.state;
    if (note !== mineNote) return;
    const r = rectOf(after?.pick?.rect);
    const moved = !r || ['x', 'y', 'w', 'h'].some((k) => Math.abs(r[k] - at.pick.rect[k]) > NOTE_STILL_PX)
      || after.viewport?.w !== at.viewport.w || after.viewport?.h !== at.viewport.h || after.selGen !== at.selGen;
    if (!shot || moved || !owns(tabId, docId)) { expire(); return; }
    try {
      const cut = await crop(shot, r, at.viewport);
      if (!cut || note !== mineNote) { expire(); return; }
      const { data, w, h } = cut;
      if (data.length > NOTE_MAX) { expire(); return; }
      const sha256 = [...new Uint8Array(await crypto.subtle.digest('SHA-256', data))].map((b) => b.toString(16).padStart(2, '0')).join('');
      mineNote.data = data;
      mineNote.picture = { state: 'ready', sha256, bytes: data.length, w, h };
      sendState();
    } catch { expire(); }
  }

  /** A chunk of the note's picture for Loop, base64; else why not. */
  function noteChunk(m) {
    if (!note || m.noteId !== note.noteId) return 'refused';
    if (m.captureId !== note.captureId || note.picture.state !== 'ready') return 'stale';
    const total = note.data.length;
    if (!Number.isInteger(m.offset) || !Number.isInteger(m.length) || m.offset < 0 || m.offset >= total || m.length <= 0 || m.length > NOTE_CHUNK) return 'refused';
    const part = note.data.subarray(m.offset, Math.min(total, m.offset + m.length));
    let text = '';
    for (let i = 0; i < part.length; i += 0x8000) text += String.fromCharCode(...part.subarray(i, i + 0x8000));
    return { type: 'noteChunk', cmdId: m.cmdId, noteId: note.noteId, captureId: note.captureId, offset: m.offset, total, sha256: note.picture.sha256, data: btoa(text) };
  }

  /** A pill's state, cut to what Loop's line shows. */
  function stateOf(s, tabId, docId, title, url) {
    return {
      // scheme://host[:port], default port dropped, host lowercase, IPv6 in brackets: as designer.sock names it.
      origin: new URL(url).origin, tabId, docId, selGen: Number.isInteger(s.selGen) ? s.selGen : 0, tabLabel: String(title ?? '').slice(0, 200),
      mode: MODES.includes(s.mode) ? s.mode : 'browse',
      ...(ENGINES.includes(s.engine) ? { engine: s.engine } : {}),
      ...(ENGINES.includes(s.drewWith) ? { drewWith: s.drewWith } : {}),
      ...(ACTIONS.includes(s.action) ? { action: s.action } : {}),
      ...(s.canCompare === true ? { canCompare: true } : {}),
      ...(s.comparing === true ? { comparing: true } : {}),
      pick: s.pick ? { name: String(s.pick.name ?? '').slice(0, 120), ...(s.pick.source ? { source: String(s.pick.source).slice(0, 300) } : {}), ...(rectOf(s.pick.rect) ? { rect: rectOf(s.pick.rect) } : {}),
        // sha256 hex of the pick as it would leave, html + '\n' + css: Loop pins it at a press (see the keeps below).
        ...(HASH.test(s.pick.hash ?? '') ? { hash: s.pick.hash } : {}),
        ...(s.mode === 'insert' && PLACES.includes(s.pick.place) ? { place: s.pick.place } : {}) } : null,
      ...(str(s.working, 80) ? { working: s.working } : {}),
      // The pill's screen, for a note's picture alone: never sent to Loop.
      viewport: rectOf({ x: 0, y: 0, ...s.viewport }),
      versions: Array.isArray(s.versions) ? s.versions.slice(0, VARIANTS_MAX).map((v) => ({ id: String(v.id).slice(0, 64), n: Number(v.n), ...(Number.isInteger(v.dropped) && v.dropped > 0 ? { dropped: v.dropped } : {}) })) : [],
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
    const state = local ? await live().catch(() => null) : null;
    const eligible = state === 'ready';
    const frame = state ? await chrome.webNavigation.getFrame({ tabId: tab.id, frameId: 0 }).catch(() => null) : null;
    if (stale() || suspended) return;
    // The page why Live stays quiet is said in, told again when it's a new one: a page loaded since has no notice.
    const page = state && frame?.documentId ? { tabId: tab.id, docId: frame.documentId } : null;
    const moved = page && (front?.tabId !== page.tabId || front.docId !== page.docId);
    if (page) front = page;
    // A sign-in away: said, and Loop isn't asked until it's done.
    if (state === 'scope') { blur(); close(); if (why?.loop === 'scope') { if (moved) tell(); } else say({ loop: 'scope' }); return; }
    if (why?.loop === 'scope') say(null);
    else if (moved && why) tell();
    // Live no longer the person's (signed out, no Pro, not offered): the channel goes with it.
    if (local && !eligible) { blur(); close(); return; }
    if (!eligible || !frame?.documentId) { blur(); return; }
    const next = { windowId: win.id, tabId: tab.id, bounds: { left: win.left, top: win.top, width: win.width, height: win.height } };
    const was = focus;
    focus = next;
    if (owner && (owner.tabId !== next.tabId || owner.docId !== frame.documentId)) release('blur');
    if (!was || snap?.tabId !== next.tabId || snap.docId !== frame.documentId) {
      // The page as it is: an open pill's own state (it answers without being owned), else nothing picked yet.
      const s = await toPill(next.tabId, frame.documentId, null, { report: true });
      if (stale() || suspended) return;
      snap = { ...stateOf(s?.state ?? {}, next.tabId, frame.documentId, tab.title, tab.url), pillRev: 0 };
      if (snap.engine) engine = snap.engine;
      else if (!s?.state) engine = 'designer';
    }
    connect();
    if (!was || was.tabId !== next.tabId || JSON.stringify(was.bounds) !== JSON.stringify(next.bounds)) sendFocus();
    sendState();
  }

  function blur() {
    const was = focus;
    focus = null;
    if (was && conn?.phase === 'welcomed') post({ type: 'blur' });
    release('blur');
  }

  // Coalesced: a burst of tab and window events is one check.
  let pending = null;
  const recheck = () => { focusGen++; clearTimeout(pending); pending = setTimeout(() => { void check(); }, 50); };
  /** Loop's line holds this ownership now: said by Loop within the last lease, in the window it was in. */
  const heldNow = () => Boolean(holding && owner?.ownerGen === holding.ownerGen && holding.until > now() && focus?.windowId === holding.windowId);
  /** Focus moved: nothing is Loop's to command until a check says where it is now. */
  function lose(reason = 'blur') {
    if (focus && conn?.phase === 'welcomed') post({ type: 'blur' });
    release(reason); focus = null; snap = null;
    // Another Loop may be installed by the next look: probed again then, once.
    probed = null;
  }
  function forgetTab(tabId, { closePaused = false } = {}) {
    if (drawing && drawing.tabId === tabId) {
      if (!drawing.done && conn) post({ type: 'cancel', drawId: drawing.drawId });
      drawing = null;
    }
    for (const [docId, entry] of completedDraws) if (entry.tabId === tabId) completedDraws.delete(docId);
    for (const [docId, entry] of paused) {
      if (entry.tabId !== tabId) continue;
      if (closePaused) void toPill(entry.tabId, entry.docId, entry.ownerGen, { own: false, reason: 'close' });
      paused.delete(docId);
    }
  }
  chrome.windows.onFocusChanged.addListener((windowId) => {
    chromeFocused = windowId !== chrome.windows.WINDOW_ID_NONE;
    if (windowId === chrome.windows.WINDOW_ID_NONE) {
      // Focus went to Loop's own line, which said within the last lease that it holds this ownership: no blur.
      if (heldNow()) return;
      // Chrome lost focus otherwise: at once, before any check can run.
      blur();
    } else if (windowId !== focus?.windowId) lose('blur');
    recheck();
  });
  chrome.windows.onBoundsChanged?.addListener(recheck);
  chrome.tabs.onActivated.addListener(() => { lose('blur'); recheck(); });
  chrome.tabs.onRemoved?.addListener((tabId) => { forgetTab(tabId); });
  chrome.tabs.onUpdated.addListener((tabId, change, tab) => {
    if (change.url || change.status === 'loading') forgetTab(tabId, { closePaused: true });
    // Another tab: only an active one that moved or loaded can become the person's own app now.
    if (tabId !== focus?.tabId) { if (tab?.active && (change.url || change.status === 'complete')) recheck(); return; }
    if (change.url || change.status === 'loading') lose('close');
    recheck();
  });
  // The lease: Loop renews it every second while it shows this snapshot; past 3 s the pill pauses ownership. A hold
  // Loop stopped saying ends too: then Chrome not having focus is a blur.
  setInterval(() => {
    const held = heldNow();
    if (owner && owner.until <= now()) release('lease');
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
      accountGen++;
      focusGen++;
      close();
      snap = null;
      probed = null;
      say(null);
      let ended = false;
      return () => { if (ended) return; ended = true; suspended--; quietUntil = 0; recheck(); };
    },
    state: () => ({ connected: conn?.phase === 'welcomed', owner, focus, why }),
  };
}
