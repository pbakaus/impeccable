// Live (REN-2536): the worker's half. The side panel's Live button opens a port named `live` and says `start`: the
// worker puts Live's fixed scripts and its pill into that tab's isolated content world. The pill then opens its own
// `live` port and asks for variants; only the worker holds the account's token, so every request to the server goes
// from here and the pill hears only what the server drew. Live is there when the browser is signed in with Pro, the
// server offers Live, and the grant holds `live:generate`.
import { isLocalApp } from '../../walks/guard.js';

const FILES = ['sanitize', 'edits', 'capture', 'render', 'checks', 'outbound', 'pill'].map((f) => `account/live/${f}.js`);
const SCOPE = 'live:generate';
/** How a stream may end, as the server says it; anything else (or no end at all) is a failed draw. */
const WHYS = ['not-started', 'too-many', 'budget', 'timeout'];

/** Whether Live can start: `ready`, `scope` (a sign-in would add `live:generate`), or null. `me`: who is signed in, when just read. */
export async function liveState(session, me = undefined) {
  if (!(await session.signedIn().catch(() => false))) return null;
  if ((me === undefined ? await session.me().catch(() => null) : me)?.pro !== true) return null;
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
    if (typeof line.pick === 'string') yield { pick: line.pick };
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

/**
 * What a pick asked for, as the server reads it and a redraw sends back: a typed ask with no action is `freeform`,
 * and an empty ask is left out.
 */
export const contextOf = ({ action, ask, pick }) => ({ action: action || 'freeform', ...(ask ? { ask } : {}), html: pick.html, css: pick.css });

/**
 * One variant drawn again with the check's `reasons`: the same events, for that variant alone. The server's receipt
 * holds for exactly this pick, variant, output and `direction`, and `context` is the pick as it was asked.
 */
export async function* redrawVariant({ pick, variant, receipt, reasons, previous, direction, context }, { request, signal }) {
  yield* events(await request('/live/redraw', { pick, variant, receipt, reasons, previous, direction, context }, signal).catch(() => null));
}

/**
 * Puts Live into the top document of tab `tabId`, once: a second start only shows the pill again, so a shown variant is
 * never stranded. Only on the person's own app as they develop it (guard.js `isLocalApp`), and only into the document
 * that was checked. Resolves to that document's id, or null.
 */
async function inject(tabId, expected = null) {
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
  if (there) await chrome.scripting.executeScript({ target: into, func: () => globalThis.ImpeccableLive.pill.start() });
  else await chrome.scripting.executeScript({ target: into, files: FILES });
  return id;
}

/**
 * Answers Live's two ports: the side panel's start, and the pill's draws. A pill is heard only from the very document
 * Live was put into, while it is still a local app; a tab that navigates loses it.
 */
export function serveLive({ session, chosen, panel }) {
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

  const request = (path, body, signal) => session.live(path, body, signal);
  const state = async () => { await chosen; return liveState(session); };

  function fromPanel(port) {
    port.onMessage.addListener(async (message) => {
      const tabId = message?.start;
      // A grant without Live's scope still opens the pill, which says to sign in again when asked to draw.
      const id = Number.isInteger(tabId) && Boolean(await state()) ? await injectOnce(tabId) : null;
      if (id) await docs.set(tabId, id);
      try { port.postMessage({ started: Boolean(id) }); } catch { /* the panel closed */ }
    });
  }

  function fromPill(port, sender) {
    const tabId = sender.tab.id;
    const post = (message) => { try { port.postMessage(message); } catch { /* the tab went */ } };
    let draws = new Set();
    let pick = null;
    let context = null;
    let directions = new Map();
    let receipts = new Map();
    let redrawn = new Set();
    let noMore = false;
    // Bumped by every stop, a new draw, a disconnect and a navigation: work that waited across one is dropped.
    let generation = 0;
    const stop = () => { generation++; for (const one of draws) one.abort(); draws = new Set(); };
    const cancels = pills.get(tabId) ?? new Set();
    pills.set(tabId, cancels);
    cancels.add(stop);
    const run = async (stream, tag = {}) => {
      const controller = new AbortController();
      draws.add(controller);
      try {
        for await (const event of stream(controller.signal)) {
          if (controller.signal.aborted) return;
          if (event.pick) pick = event.pick;
          if (event.direction) directions.set(event.direction.index, event.direction.text);
          if (event.variant) receipts.set(event.variant.index, event.variant.receipt);
          if (event.failed === 'too-many' && tag.redraw !== undefined) noMore = true;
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
      if (message?.draw) stop();
      const at = generation;
      const still = () => generation === at;
      const ours = isLocalApp(sender.url) && (await docs.is(tabId, sender.documentId));
      const now = ours ? await state() : 'gone';
      if (!still()) return;
      const refused = now === 'ready' ? null : now === 'scope' ? 'scope' : now === 'gone' ? 'failed' : 'not-pro';
      if (refused) {
        const tag = message?.redraw ? { redraw: message.redraw.variant, draw: message.redraw.id } : { draw: message?.draw?.id };
        post(message?.snap ? { snap: null } : { ...tag, failed: refused });
        return;
      }
      // The tab as it looks before any variant shows, for Compare. Chrome pictures a window's active tab, so only while
      // Live's tab is that one and still shows the document Live was put into; else no picture, and no Compare.
      if (message?.snap) {
        const [tab, frame] = await Promise.all([chrome.tabs.get(tabId).catch(() => null), chrome.webNavigation.getFrame({ tabId, frameId: 0 }).catch(() => null)]);
        const shown = tab?.active === true && frame?.documentId === sender.documentId && still();
        const shot = shown ? await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' }).catch(() => null) : null;
        post({ snap: still() ? shot : null });
        return;
      }
      if (message?.draw) {
        pick = null; directions = new Map(); receipts = new Map(); redrawn = new Set(); noMore = false;
        const { action, ask, pick: picked, id } = message.draw;
        context = contextOf({ action, ask, pick: picked });
        await run((signal) => drawVariants({ context, pick: picked }, { request, signal }), { draw: id });
      } else if (message?.redraw) {
        const { variant, reasons, previous, id } = message.redraw;
        // One redraw a variant at most, and none after the server said no more; a variant the stream never named fails.
        if (!pick || !receipts.has(variant) || !directions.has(variant)) { post({ redraw: variant, draw: id, failed: 'failed' }); return; }
        if (noMore || redrawn.has(variant)) { post({ redraw: variant, draw: id, failed: 'too-many' }); return; }
        redrawn.add(variant);
        const direction = directions.get(variant);
        await run((signal) => redrawVariant({ pick, variant, receipt: receipts.get(variant), reasons, previous, direction, context }, { request, signal }), { redraw: variant, draw: id });
      }
    });
    port.onDisconnect.addListener(() => { stop(); cancels.delete(stop); });
  }

  /** One injection a tab at a time, whoever asks (the panel's start or Loop's): a second waits for the first. */
  const injecting = new Map();
  const injectOnce = (tabId, expected = null) => {
    // In turn: the second finds Live already there and only shows the pill again.
    const run = (injecting.get(tabId) ?? Promise.resolve()).then(() => inject(tabId, expected).catch(() => null));
    injecting.set(tabId, run);
    void run.finally(() => { if (injecting.get(tabId) === run) injecting.delete(tabId); });
    return run;
  };
  /** Live into tab `tabId` and remembered as that tab's document, as the panel's start does: for Loop (account/live/loop.js). */
  async function start(tabId, expected) {
    if ((await state()) !== 'ready') return null;
    const id = await injectOnce(tabId, expected);
    if (id) await docs.set(tabId, id);
    return id;
  }

  chrome.runtime.onConnect.addListener((port) => {
    if (port.name !== 'live') return;
    const sender = port.sender;
    if (sender?.id !== chrome.runtime.id) { port.disconnect(); return; }
    if (!sender.tab && typeof sender.url === 'string' && sender.url.startsWith(panel)) fromPanel(port);
    else if (Number.isInteger(sender.tab?.id) && sender.frameId === 0 && typeof sender.documentId === 'string') fromPill(port, sender);
    else port.disconnect();
  });
  return { start };
}
