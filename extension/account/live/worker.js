// Live (REN-2536): the worker's half. Loop asks for Live on the person's app (account/live/loop.js `start`): the worker
// puts Live's fixed scripts and its pill into that tab's isolated content world. The pill then opens its own `live` port
// and asks for variants; only the worker holds the account's token, so every request to the server goes from here and
// the pill hears only what the server drew. Live is there when the browser is signed in with Pro, the server offers
// Live, and the grant holds `live:generate`. Live has no button in the side panel (Paul, Loop 01a24ee6): without Loop the
// pill only says what's missing (`notice`, REN-3110).
import { isLocalApp } from '../../walks/guard.js';

const FILES = ['sanitize', 'edits', 'capture', 'render', 'outbound', 'pill'].map((f) => `account/live/${f}.js`);
const SCOPE = 'live:generate';
/** Persistent marker in `chrome.storage.local` so the one-time Loop install notice never repeats across tabs or launches. */
export const ABSENT_SEEN = 'liveLoopAbsentSeen';
/** How a stream may end, as the server says it; anything else (or no end at all) is a failed draw. */
const WHYS = ['not-started', 'too-many', 'budget', 'timeout'];

/** Whether Live can start: `ready`, `scope` (a sign-in would add `live:generate`), or null. */
export async function liveState(session) {
  if (!(await session.signedIn().catch(() => false))) return null;
  if ((await session.me().catch(() => null))?.pro !== true) return null;
  if (!(await session.liveOffered())) return null;
  if (await session.holds(SCOPE)) return 'ready';
  return (await session.asks(SCOPE)) ? 'scope' : null;
}

/** The server's NDJSON lines, parsed one by one; a line that is not JSON is skipped. The reader is cancelled when left. */
async function* lines(response) {
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';
  const parse = (line) => { try { return JSON.parse(line); } catch { return null; } };
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      buffer += decoder.decode(value, { stream: true });
      for (let at = buffer.indexOf('\n'); at >= 0; at = buffer.indexOf('\n')) {
        const line = buffer.slice(0, at).trim();
        buffer = buffer.slice(at + 1);
        if (line) yield parse(line);
      }
    }
    if (buffer.trim()) yield parse(buffer.trim());
  } finally {
    reader.cancel().catch(() => undefined);
  }
}

/** Why a request was refused, by its status: the same words the stream's `failed` uses where they mean the same. */
async function refusal(response) {
  if (!response) return 'failed';
  const error = (await response.json().catch(() => null))?.error;
  if (response.status === 403) return error === 'insufficient_scope' ? 'scope' : 'not-pro';
  if (response.status === 429) return 'too-many';
  if (response.status === 503) return 'not-started';
  return 'failed';
}

const index = (n) => Number.isInteger(n) && n >= 0 && n < 8;

/**
 * A response as Live's events: `{ pick }`, `{ direction: { index, text } }`, `{ variant: { index, receipt, html|edits,
 * css } }`, then exactly one of `{ done, partial? }` or `{ failed: why }`. A stream that stops without one failed.
 */
async function* events(response) {
  if (!response?.ok || !response.body) { yield { failed: await refusal(response) }; return; }
  for await (const line of lines(response)) {
    if (!line || typeof line !== 'object') continue;
    if (line.done === true) { yield { done: true, ...(line.partial === true ? { partial: true } : {}) }; return; }
    if (line.failed) { yield { failed: WHYS.includes(line.why) ? line.why : 'failed' }; return; }
    if (typeof line.pick === 'string') yield { pick: line.pick, ...(line.sight === true ? { sight: true } : {}) };
    else if (index(line.direction)) yield { direction: { index: line.direction, text: String(line.text ?? '') } };
    else if (index(line.variant) && (typeof line.html === 'string' || Array.isArray(line.edits))) {
      yield { variant: {
        index: line.variant, receipt: typeof line.receipt === 'string' ? line.receipt : null, css: typeof line.css === 'string' ? line.css : '',
        ...(Array.isArray(line.edits) ? { edits: line.edits } : { html: line.html }),
      } };
    }
  }
  yield { failed: 'failed' };
}

/**
 * The variants the server draws for a picked element: the one place Live's draw reaches the network. `request(path,
 * body, signal)` is the session's Live request; `signal` cancels the fetch, and the server stops drawing.
 */
export async function* drawVariants({ context, pick }, { request, signal }) {
  const body = { ...context, label: pick.label, url: pick.url };
  yield* events(await request('/live/variants', body, signal).catch(() => null));
}

/** Content-free visual broken-variant check; fails open on network or server errors. */
export async function checkVariant(body, { request, signal }) {
  const res = await request('/live/variant-check', body, signal).catch(() => null);
  if (!res?.ok) return { drop: false, reason: 'ok' };
  const json = await res.json().catch(() => null);
  return {
    drop: json?.drop === true,
    reason: typeof json?.reason === 'string' ? json.reason : 'ok',
  };
}

/** Content-free voice-to-element routing; fails open to null ref on errors. */
export async function routeVoice(body, { request, signal }) {
  const res = await request('/live/voice-element', body, signal).catch(() => null);
  if (!res?.ok) return { ref: null, confidence: 0 };
  const json = await res.json().catch(() => null);
  return {
    ref: typeof json?.ref === 'string' ? json.ref : null,
    confidence: typeof json?.confidence === 'number' ? json.confidence : 0,
  };
}

/**
 * What a pick asked for, as the server reads it: a typed ask with no action is `freeform`,
 * and an empty ask is left out.
 */
export const contextOf = ({ action, ask, pick }) => ({ action: action || 'freeform', ...(ask ? { ask } : {}), html: pick.html, css: pick.css });

/**
 * Puts Live into the top document of tab `tabId`, once: a second start only shows the pill again, so a shown variant is
 * never stranded. Only on the person's own app as they develop it (guard.js `isLocalApp`), and only into the document
 * that was checked. `quiet`: the pill is put there but doesn't start picking (a notice). Resolves to that document's id,
 * or null.
 */
async function inject(tabId, expected = null, quiet = false) {
  const frame = await chrome.webNavigation.getFrame({ tabId, frameId: 0 }).catch(() => null);
  if (!frame || !isLocalApp(frame.url)) return null;
  // Only into the document it was asked for (Loop's own): a tab that navigated since gets nothing.
  if (expected && frame.documentId !== expected) return null;
  // A Chrome without document ids injects into frame 0 and checks again that it is still the same address after.
  const target = frame.documentId ? { tabId, documentIds: [frame.documentId] } : { tabId, frameIds: [0] };
  const [{ result: there, documentId } = {}] = await chrome.scripting.executeScript({ target, func: () => Boolean(globalThis.ImpeccableLive?.pill) });
  const id = frame.documentId ?? documentId;
  if (!id) return null;
  if (!frame.documentId) {
    const now = await chrome.webNavigation.getFrame({ tabId, frameId: 0 }).catch(() => null);
    if (!now || now.documentId !== id || !isLocalApp(now.url)) return null;
  }
  const into = { tabId, documentIds: [id] };
  if (there) { if (!quiet) await chrome.scripting.executeScript({ target: into, func: () => globalThis.ImpeccableLive.pill.start() }); return id; }
  // The pill reads `quiet` once, as it loads (pill.js), and starts picking only without it.
  if (quiet) await chrome.scripting.executeScript({ target: into, func: () => { (globalThis.ImpeccableLive ??= {}).quiet = true; } });
  await chrome.scripting.executeScript({ target: into, files: FILES });
  return id;
}

/**
 * Answers the pill's port: its draws, and its notice's presses. A pill is heard only from the very document Live was put
 * into, while it is still a local app; a tab that navigates loses it. `signIn()`: the account's sign-in, for a notice
 * that asks for Live's scope.
 */
export function serveLive({ session, chosen, signIn }) {
  // The document Live was put into, one key per tab (so two tabs never write over each other), kept for the browser
  // session so a worker Chrome restarts still knows them.
  const docs = {
    key: (tabId) => `liveDoc:${tabId}`,
    async is(tabId, documentId) {
      return typeof documentId === 'string' && (await chrome.storage.session.get(docs.key(tabId)).catch(() => ({})))[docs.key(tabId)] === documentId;
    },
    async set(tabId, documentId) {
      await (documentId ? chrome.storage.session.set({ [docs.key(tabId)]: documentId }) : chrome.storage.session.remove(docs.key(tabId))).catch(() => undefined);
    },
  };
  /** Each tab's pill connections, cancelled when the tab navigates or closes. */
  const pills = new Map();
  const forget = (tabId) => { void docs.set(tabId, null); for (const cancel of pills.get(tabId) ?? []) cancel(); };
  chrome.webNavigation.onCommitted.addListener(({ tabId, frameId }) => { if (frameId === 0) forget(tabId); });
  chrome.tabs.onRemoved.addListener((tabId) => forget(tabId));
  let activationSeq = 0;
  const bumpActivation = () => { activationSeq++; };
  chrome.tabs.onActivated?.addListener?.(bumpActivation);
  chrome.tabs.onAttached?.addListener?.(bumpActivation);
  chrome.tabs.onMoved?.addListener?.(bumpActivation);
  chrome.windows?.onFocusChanged?.addListener?.(bumpActivation);

  const request = (path, body, signal) => session.live(path, body, signal);
  const state = async () => { await chosen; return liveState(session); };

  /** Notices the person closed, as `<origin> <reason>`, for the browser session: one closed stays closed on that app. */
  const OFF = 'liveNoticeOff';
  const originOf = (url) => { try { return new URL(url).origin; } catch { return null; } };
  const offKey = (url, key) => (originOf(url) ? `${originOf(url)} ${key}` : null);
  const offList = async () => (await chrome.storage.session.get(OFF).catch(() => ({})))[OFF] ?? [];
  const keyOf = (why) => (why?.designer ?? (why?.found ? 'found' : why?.loop));
  let absentTold = false;
  let absentPending = false;
  const absentSeen = async () => absentTold || Boolean((await chrome.storage.local?.get(ABSENT_SEEN).catch(() => ({})))?.[ABSENT_SEEN]);
  const markAbsentSeen = async () => {
    absentTold = true;
    await chrome.storage.local?.set({ [ABSENT_SEEN]: true }).catch(() => undefined);
  };

  /** A press on the notice: its Copy is the pill's own; these need the worker. */
  async function noticePress(press, sender) {
    if (press.notice === 'settings') await chrome.tabs.create({ url: chrome.runtime.getURL('popup/settings.html') }).catch(() => undefined);
    else if (press.notice === 'sign-in') await signIn?.();
    else if (press.notice === 'closed' && ['absent', 'found', 'closed', 'account', 'update', 'scope', 'none'].includes(press.key)) {
      if (press.key === 'absent') await markAbsentSeen();
      const key = offKey(sender.url, press.key);
      const off = await offList();
      if (key && !off.includes(key)) await chrome.storage.session.set({ [OFF]: [...off, key] }).catch(() => undefined);
    }
  }

  function fromPill(port, sender) {
    const tabId = sender.tab.id;
    const post = (message) => { try { port.postMessage(message); } catch { /* the tab went */ } };
    let draws = new Set();
    const sightDraws = new Set();
    const sightControllers = new Map();
    const revokeSight = (drawId) => {
      sightDraws.delete(drawId);
      const set = sightControllers.get(drawId);
      if (set) {
        for (const c of set) c.abort();
        sightControllers.delete(drawId);
      }
    };
    const clearAllSight = () => {
      sightDraws.clear();
      for (const set of sightControllers.values()) for (const c of set) c.abort();
      sightControllers.clear();
    };
    // Bumped by every stop, a new draw, a disconnect and a navigation: work that waited across one is dropped.
    let generation = 0;
    const stop = () => { generation++; clearAllSight(); for (const one of draws) one.abort(); draws = new Set(); };
    const cancels = pills.get(tabId) ?? new Set();
    pills.set(tabId, cancels);
    cancels.add(stop);
    const run = async (stream, tag = {}) => {
      const controller = new AbortController();
      draws.add(controller);
      try {
        for await (const event of stream(controller.signal)) {
          if (controller.signal.aborted) return;
          if (typeof event.pick === 'string' && tag.draw !== undefined) {
            if (event.sight === true) sightDraws.add(tag.draw);
            else revokeSight(tag.draw);
          }
          // The receipt stays here: the pill needs only the variant.
          const { receipt: _receipt, ...variant } = event.variant ?? {};
          post({ ...tag, ...event, ...(event.variant ? { variant } : {}) });
        }
      } catch {
        if (!controller.signal.aborted) post({ ...tag, failed: 'failed' });
      } finally {
        draws.delete(controller);
      }
    };

    port.onMessage.addListener(async (message) => {
      // Cancelling is settled before anything waits: a stop, or the draw that replaces the last.
      if (message?.stop) { stop(); return; }
      if (message?.sightOff !== undefined) { revokeSight(message.sightOff); return; }
      if (message?.draw) stop();
      const at = generation;
      const still = () => generation === at;
      const ours = isLocalApp(sender.url) && (await docs.is(tabId, sender.documentId));
      if (typeof message?.notice === 'string') { if (ours) await noticePress(message, sender); return; }
      const now = ours ? await state() : 'gone';
      if (!still()) return;
      const refused = now === 'ready' ? null : now === 'scope' ? 'scope' : now === 'gone' ? 'failed' : 'not-pro';
      if (refused) {
        if (message?.checkVariant) {
          post({ variantCheck: { draw: message.checkVariant.draw, index: message.checkVariant.index, drop: false, reason: 'ok' } });
          return;
        }
        if (message?.voiceElement) {
          post({ voiceElement: { id: message.voiceElement.id, ref: null, confidence: 0 } });
          return;
        }
        const tag = { draw: message?.draw?.id };
        const snapId = typeof message?.snap === 'object' ? message.snap?.id : undefined;
        post(message?.snap ? (snapId !== undefined ? { snap: null, snapId } : { snap: null }) : { ...tag, failed: refused });
        return;
      }
      // The tab as it looks before any variant shows, for Compare. Chrome pictures a window's active tab, so only while
      // Live's tab is that one and still shows the document Live was put into across the entire capture window.
      if (message?.snap) {
        const snapId = typeof message.snap === 'object' ? message.snap.id : undefined;
        const replySnap = (url) => post(snapId !== undefined ? { snap: url, snapId } : { snap: url });
        const activeSameDoc = async () => {
          const [tab, frame] = await Promise.all([
            chrome.tabs.get(tabId).catch(() => null),
            chrome.webNavigation.getFrame({ tabId, frameId: 0 }).catch(() => null),
          ]);
          return tab?.active === true && frame?.documentId === sender.documentId && still() ? tab : null;
        };
        const startSeq = activationSeq;
        let switched = false;
        const onActivated = () => { switched = true; };
        chrome.tabs.onActivated?.addListener?.(onActivated);
        try {
          const before = await activeSameDoc();
          if (!before || switched || activationSeq !== startSeq) { replySnap(null); return; }
          const shot = await chrome.tabs.captureVisibleTab(before.windowId, { format: 'png' }).catch(() => null);
          const after = shot && !switched && activationSeq === startSeq ? await activeSameDoc() : null;
          const valid = Boolean(after && after.windowId === before.windowId && !switched && activationSeq === startSeq);
          replySnap(valid ? shot : null);
        } finally {
          chrome.tabs.onActivated?.removeListener?.(onActivated);
        }
        return;
      }
      if (message?.checkVariant) {
        const { draw: drawId, index: variantIndex, ...body } = message.checkVariant;
        if (!sightDraws.has(drawId)) {
          post({ variantCheck: { draw: drawId, index: variantIndex, drop: false, reason: 'ok' } });
          return;
        }
        const controller = new AbortController();
        draws.add(controller);
        let forDraw = sightControllers.get(drawId);
        if (!forDraw) { forDraw = new Set(); sightControllers.set(drawId, forDraw); }
        forDraw.add(controller);
        const sightRequest = async (path, reqBody, signal) => {
          if (signal?.aborted || !sightDraws.has(drawId) || !still()) return null;
          return request(path, reqBody, signal);
        };
        try {
          const checked = await checkVariant(body, { request: sightRequest, signal: controller.signal });
          if (!controller.signal.aborted && still() && sightDraws.has(drawId)) {
            post({ variantCheck: { draw: drawId, index: variantIndex, ...checked } });
          }
        } finally {
          draws.delete(controller);
          forDraw.delete(controller);
          if (!forDraw.size && sightControllers.get(drawId) === forDraw) sightControllers.delete(drawId);
        }
        return;
      }
      if (message?.voiceElement) {
        const { id, ...body } = message.voiceElement;
        const controller = new AbortController();
        draws.add(controller);
        let answered = false;
        try {
          const routed = await routeVoice(body, { request, signal: controller.signal });
          if (!controller.signal.aborted) {
            post({ voiceElement: { id, ...routed } });
            answered = true;
          }
        } finally {
          draws.delete(controller);
          if (!answered) post({ voiceElement: { id, ref: null, confidence: 0 } });
        }
        return;
      }
      if (message?.draw) {
        const { action, ask, pick: picked, id } = message.draw;
        const context = contextOf({ action, ask, pick: picked });
        await run((signal) => drawVariants({ context, pick: picked }, { request, signal }), { draw: id });
      }
    });
    port.onDisconnect.addListener(() => { stop(); cancels.delete(stop); });
  }

  /** One injection a tab at a time, whoever asks (Loop's start or a notice): a second waits for the first. */
  const injecting = new Map();
  const injectOnce = (tabId, expected = null, quiet = false) => {
    // In turn: the second finds Live already there and only shows the pill again.
    const run = (injecting.get(tabId) ?? Promise.resolve()).then(() => inject(tabId, expected, quiet).catch(() => null));
    injecting.set(tabId, run);
    void run.finally(() => { if (injecting.get(tabId) === run) injecting.delete(tabId); });
    return run;
  };
  /** Live into tab `tabId` and remembered as that tab's document: for Loop (account/live/loop.js). Injected quietly so
   * focusing a tab never enters picker mode before Loop takes ownership in browse mode. */
  async function start(tabId, expected) {
    if ((await state()) !== 'ready') return null;
    const id = await injectOnce(tabId, expected, true);
    if (id) await docs.set(tabId, id);
    return id;
  }

  /**
   * Why Live stays quiet, said by the pill in document `docId` of tab `tabId` (loop.js `notice`), unless the person closed
   * that notice on this app; null takes it away. A notice never starts the picker, and never covers a pill in use. Only
   * the latest word for a document is said: one still on its way when a newer comes is dropped.
   */
  const latest = new Map();
  async function notice({ tabId, docId }, why) {
    const isAbsent = Boolean(why) && keyOf(why) === 'absent';
    if (isAbsent) {
      if (absentPending || absentTold) return;
      absentPending = true;
    }
    const turn = (latest.get(docId) ?? 0) + 1;
    latest.set(docId, turn);
    const tell = async () => {
      if (latest.get(docId) !== turn) return null;
      return chrome.tabs.sendMessage(tabId, { liveLoop: { notice: why } }, { documentId: docId }).catch(() => null);
    };
    try {
      if (!why) { await tell(); return; }
      if (isAbsent && await absentSeen()) return;
      if (!(await state())) return;
      const frame = await chrome.webNavigation.getFrame({ tabId, frameId: 0 }).catch(() => null);
      if (frame?.documentId !== docId || (await offList()).includes(offKey(frame.url, keyOf(why)))) return;
      // Loop's word on the designer is for one origin: another app's page isn't told it.
      if (why.designer && originOf(frame.url) !== why.origin) return;
      const id = await injectOnce(tabId, docId, true);
      if (id !== docId || latest.get(docId) !== turn) return;
      await docs.set(tabId, id);
      const ack = await tell();
      if (isAbsent && ack?.ok === true) await markAbsentSeen();
    } finally {
      if (isAbsent) absentPending = false;
    }
  }

  chrome.runtime.onConnect.addListener((port) => {
    if (port.name !== 'live') return;
    const sender = port.sender;
    if (sender?.id === chrome.runtime.id && Number.isInteger(sender.tab?.id) && sender.frameId === 0 && typeof sender.documentId === 'string') fromPill(port, sender);
    else port.disconnect();
  });
  return { start, notice };
}
