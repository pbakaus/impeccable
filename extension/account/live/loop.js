// Live via Loop (REN-2916, pristine docs/picks/ren-2916-loop-live/ALPHA-SLICE.md, which wins over CHANNEL.md for the
// alpha): the extension's end of the native-messaging channel to Impeccable Loop. While a window whose active tab is the
// person's own app on a loopback host has focus, and Live is theirs (Pro, offered, `live:generate`), the worker opens
// the channel, proves the account through our server, says where the window is, and sends the pill's state. Loop takes
// the tab over only where the person's own designer is bound (`own`); only then does the pill hide its bar, and it comes
// back the moment the 3-second lease lapses, focus leaves, or the channel goes. Commands run only for the snapshot the
// person saw (ownerGen, docId, selGen, rev), checked again after every wait. Without Loop, or when it refuses, nothing
// here reaches the pill: it behaves exactly as without this file.
import { isLoopLiveOrigin } from '../../walks/guard.js';
import { PRODUCTION } from '../flow.js';

const PROTO = 1;
export const LEASE_MS = 3000;
const DRAW_MAX = 256 * 1024;
const VARIANT_MAX = 64 * 1024;
const VARIANTS_MAX = 3;
/** After a refusal, the channel isn't tried again for this long: a Loop that said no isn't asked every focus. */
const REFUSED_MS = 60_000;
const KINDS = new Set(['version', 'steer', 'keep', 'letGo']);

/** The host Loop registers for the server the extension uses: production's, or staging Loop's for every other. */
export const hostFor = (issuer) => (issuer === PRODUCTION ? 'style.impeccable.loop_live' : 'style.impeccable.loop_live_staging');

const id = () => crypto.randomUUID();
const str = (v, max) => typeof v === 'string' && v.length <= max;

/**
 * Serves the channel. `ready()`: whether Live is the person's now (live/worker.js `liveState` is 'ready'). `inject(tabId)`:
 * puts Live into the tab (live/worker.js), for a tab Loop owns before the person opened Live in it.
 */
export function serveLoop({ session, chosen, issuer, ready, inject, now = () => Date.now() }) {
  // A browser without windows or native messaging (Firefox's build, a test's stub) has no Loop to reach.
  if (!chrome.windows?.onFocusChanged || typeof chrome.runtime?.connectNative !== 'function') return null;
  let conn = null; // { port, n, welcomed }
  let n = 0;
  let refusedUntil = 0;
  /** The focused window's local tab: { windowId, tabId, bounds }, or null. */
  let focus = null;
  /** The pill's last state for the focused tab: { tabId, docId, selGen, rev, ... }. */
  let snap = null;
  /** Ownership: { ownerGen, tabId, docId, until }, or null. */
  let owner = null;
  /** The draw in flight: { drawId, docId, selGen, tabId }. */
  let drawing = null;
  /** The last 20 commands' outcomes, by cmdId: a repeated command answers the same. */
  const done = new Map();

  const post = (message) => { try { conn?.port.postMessage(message); } catch { /* the channel went */ } };
  const toPill = (tabId, liveLoop) => chrome.tabs.sendMessage(tabId, { liveLoop }, { frameId: 0 }).catch(() => undefined);

  function release() {
    if (!owner) return;
    const { tabId } = owner;
    owner = null;
    void toPill(tabId, { own: false });
  }

  function close() {
    const was = conn;
    conn = null;
    drawing = null;
    release();
    try { was?.port.disconnect(); } catch { /* gone already */ }
  }

  function connect() {
    if (conn || now() < refusedUntil) return;
    let port;
    try { port = chrome.runtime.connectNative(hostFor(issuer())); } catch { return; }
    const mine = { port, n: ++n, welcomed: false };
    conn = mine;
    port.onDisconnect.addListener(() => {
      void chrome.runtime.lastError; // no Loop installed, or it went: read so Chrome doesn't log it
      if (conn === mine) { conn = null; drawing = null; release(); }
    });
    port.onMessage.addListener((message) => { if (conn === mine) void heard(mine, message); });
    post({ type: 'hello', protoMin: PROTO, protoMax: PROTO });
  }

  const sendFocus = () => { if (conn?.welcomed && focus) post({ type: 'focus', windowBounds: focus.bounds }); };
  function sendState() {
    if (!conn?.welcomed || !focus || snap?.tabId !== focus.tabId) return;
    const { tabId, docId, selGen, rev, tabLabel, mode, pick, drawing: draw, versions, shownVariantId } = snap;
    post({
      type: 'state', conn: conn.n, tabId, docId, selGen, rev, ownerGen: owner?.tabId === tabId ? owner.ownerGen : null,
      tabLabel, mode, ...(pick ? { pick } : {}), ...(draw ? { drawing: draw } : {}), versions, ...(shownVariantId ? { shownVariantId } : {}),
      noteOn: false, engine: 'designer', designerConnected: true,
      capabilities: { instant: false, voice: false, designer: true, notes: false },
    });
  }

  /** Whether `tabId` is still Loop's to command: a current, unexpired lease on the focused tab's same document. */
  const owns = (tabId, docId) => Boolean(conn?.welcomed && owner && owner.until > now() && owner.tabId === tabId && focus?.tabId === tabId && owner.docId === docId);

  async function heard(mine, m) {
    if (!m || typeof m !== 'object') return;
    if (m.type === 'refuse') { refusedUntil = now() + REFUSED_MS; close(); return; }
    if (m.type === 'challenge') {
      if (!str(m.nonce, 512)) { close(); return; }
      const response = await session.live('/live/loop-assertion', { nonce: m.nonce }).catch(() => null);
      const assertion = response?.ok ? (await response.json().catch(() => null))?.assertion : null;
      if (conn !== mine) return;
      if (!str(assertion, 4096)) { close(); return; }
      post({ type: 'assertion', assertion, nonce: m.nonce });
      return;
    }
    if (m.type === 'welcome') {
      if (m.proto !== PROTO) { close(); return; }
      mine.welcomed = true;
      sendFocus();
      sendState();
      return;
    }
    if (!mine.welcomed) return;
    if (m.type === 'own') {
      // Only for the snapshot Loop was sent: the focused tab's, at this rev.
      if (!Number.isInteger(m.ownerGen) || !focus || snap?.tabId !== focus.tabId || m.rev !== snap.rev) return;
      const tabId = focus.tabId;
      owner = { ownerGen: m.ownerGen, tabId, docId: snap.docId, until: now() + LEASE_MS };
      // Live goes into the tab now, as the panel's Live button would put it there: not before Loop owns it.
      await inject(tabId).catch(() => null);
      if (owner?.ownerGen === m.ownerGen) await toPill(tabId, { own: true, ownerGen: m.ownerGen });
      return;
    }
    if (m.type === 'showing') {
      if (owner && m.ownerGen === owner.ownerGen && focus?.tabId === owner.tabId) owner.until = now() + LEASE_MS;
      return;
    }
    if (m.type === 'cmd') { post({ type: 'ack', cmdId: m.cmdId, outcome: await command(m) }); return; }
    if (m.type === 'versions') {
      const at = drawing;
      if (!at || m.drawId !== at.drawId || !owns(at.tabId, at.docId) || snap?.selGen !== at.selGen) return;
      const variants = Array.isArray(m.variants) ? m.variants.slice(0, VARIANTS_MAX) : [];
      const ok = variants.filter((v) => str(v?.id, 64) && Number.isInteger(v.n) && str(v.html, VARIANT_MAX) && (v.css === undefined || str(v.css, VARIANT_MAX)));
      if (ok.length) await toPill(at.tabId, { versions: { drawId: at.drawId, variants: ok.map(({ id: vid, n: vn, html, css }) => ({ id: vid, n: vn, html, css: css ?? '' })) } });
      return;
    }
    if (m.type === 'drawRefused') {
      if (drawing && m.drawId === drawing.drawId) { await toPill(drawing.tabId, { drawRefused: { drawId: m.drawId, reason: String(m.reason ?? '').slice(0, 60) } }); drawing = null; }
      return;
    }
    if (m.type === 'keepAck') {
      if (owner && str(m.txId, 64) && ['sent', 'applied', 'refused'].includes(m.outcome)) await toPill(owner.tabId, { keepAck: { txId: m.txId, outcome: m.outcome } });
    }
  }

  /** One command from Loop: run only for what the person saw, and checked again once the pill has done it. */
  async function command(m) {
    if (!str(m.cmdId, 64) || !KINDS.has(m.kind)) return 'refused';
    if (done.has(m.cmdId)) return done.get(m.cmdId);
    const settle = (outcome) => {
      done.set(m.cmdId, outcome);
      if (done.size > 20) done.delete(done.keys().next().value);
      return outcome;
    };
    if (!owner || m.ownerGen !== owner.ownerGen || !snap) return settle('refused');
    const { tabId, docId } = owner;
    if (!owns(tabId, snap.docId) || m.docId !== snap.docId || m.selGen !== snap.selGen) return settle('stale');
    if (m.kind === 'keep' && m.rev !== snap.rev) return settle('stale');
    const cmd = { kind: m.kind, ...(m.kind === 'version' || m.kind === 'keep' ? { variantId: String(m.variantId ?? '') } : {}), ...(m.kind === 'steer' ? { text: String(m.text ?? '').slice(0, 2000) } : {}) };
    const answer = await toPill(tabId, { cmd, ownerGen: m.ownerGen, selGen: m.selGen });
    // Still Loop's, for the same document, once the pill answered: else nothing it did is claimed.
    if (!owns(tabId, docId) || owner?.ownerGen !== m.ownerGen) return settle('stale');
    return settle(['done', 'stale', 'refused'].includes(answer?.outcome) ? answer.outcome : 'refused');
  }

  /** The pill's own messages, only while Loop owns its tab, only from the document Loop owns. */
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    const m = message?.liveLoop;
    if (!m || sender?.id !== chrome.runtime.id || sender.frameId !== 0 || !Number.isInteger(sender.tab?.id) || !isLoopLiveOrigin(sender.url ?? '')) return false;
    const tabId = sender.tab.id;
    const docId = sender.documentId;
    if (m.state) {
      const s = m.state;
      snap = {
        tabId, docId, selGen: Number(s.selGen) || 0, rev: Number(s.rev) || 0, tabLabel: String(sender.tab.title ?? '').slice(0, 200),
        mode: ['pick', 'insert', 'remove', 'note'].includes(s.mode) ? s.mode : 'pick',
        pick: s.pick ? { name: String(s.pick.name ?? '').slice(0, 120), ...(s.pick.source ? { source: String(s.pick.source).slice(0, 300) } : {}), rect: s.pick.rect } : null,
        drawing: s.drawing && drawing?.drawId === s.drawing.drawId ? { drawId: s.drawing.drawId, engine: 'designer' } : null,
        versions: Array.isArray(s.versions) ? s.versions.slice(0, VARIANTS_MAX).map((v) => ({ id: String(v.id), n: Number(v.n) })) : [],
        shownVariantId: s.shownVariantId ? String(s.shownVariantId) : null,
      };
      sendState();
      reply({ ok: true });
      return false;
    }
    if (!owns(tabId, docId)) { reply({ ok: false }); return false; }
    if (m.draw) {
      const d = m.draw;
      const draw = { type: 'draw', txId: id(), drawId: id(), docId, selGen: snap.selGen, origin: new URL(sender.url).origin, element: d.element, steer: d.steer == null ? null : String(d.steer).slice(0, 2000) };
      if (JSON.stringify(draw).length > DRAW_MAX) { reply({ ok: false, why: 'too-big' }); return false; }
      if (drawing && conn) post({ type: 'cancel', drawId: drawing.drawId });
      drawing = { drawId: draw.drawId, docId, selGen: snap.selGen, tabId };
      post(draw);
      reply({ ok: true, drawId: draw.drawId });
      return false;
    }
    if (m.keep) {
      const txId = id();
      post({ type: 'keep', txId, drawId: String(m.keep.drawId), variantId: String(m.keep.variantId) });
      reply({ ok: true, txId });
      return false;
    }
    reply({ ok: false });
    return false;
  });

  /** Where focus is: the focused window's active tab, when it's the person's own app on loopback and Live is theirs. */
  async function check() {
    await chosen;
    const win = await chrome.windows.getLastFocused({ populate: false }).catch(() => null);
    const [tab] = win?.focused ? await chrome.tabs.query({ active: true, windowId: win.id }).catch(() => []) : [];
    const local = tab && isLoopLiveOrigin(tab.url ?? '') && (await ready().catch(() => false));
    const next = local ? { windowId: win.id, tabId: tab.id, bounds: { left: win.left, top: win.top, width: win.width, height: win.height } } : null;
    const was = focus;
    focus = next;
    if (!next) {
      if (was && conn?.welcomed) post({ type: 'blur' });
      release();
      return;
    }
    if (owner && owner.tabId !== next.tabId) release();
    // A tab Loop hasn't owned yet: its first snapshot is the document itself, nothing picked.
    const frame = await chrome.webNavigation.getFrame({ tabId: next.tabId, frameId: 0 }).catch(() => null);
    if (frame?.documentId && (snap?.tabId !== next.tabId || snap.docId !== frame.documentId)) {
      snap = { tabId: next.tabId, docId: frame.documentId, selGen: 0, rev: 0, tabLabel: String(tab.title ?? '').slice(0, 200), mode: 'pick', pick: null, drawing: null, versions: [], shownVariantId: null };
    }
    connect();
    if (!was || was.tabId !== next.tabId || JSON.stringify(was.bounds) !== JSON.stringify(next.bounds)) sendFocus();
    sendState();
  }

  chrome.windows.onFocusChanged.addListener(() => { void check(); });
  chrome.windows.onBoundsChanged?.addListener(() => { void check(); });
  chrome.tabs.onActivated.addListener(() => { void check(); });
  chrome.tabs.onUpdated.addListener((tabId, change) => { if (tabId === focus?.tabId || change.status === 'complete') void check(); });
  // The lease: Loop renews it every second while it shows this snapshot; past 3 s the pill has its bar again.
  setInterval(() => { if (owner && owner.until <= now()) release(); }, 500).unref?.();
  void check();

  return { check, state: () => ({ connected: Boolean(conn?.welcomed), owner, focus }) };
}
