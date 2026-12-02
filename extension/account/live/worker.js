// Live (REN-2536): the worker's half. The side panel's Live button opens a port named `live` and says `start`: the
// worker puts Live's fixed scripts and its pill into that tab's isolated content world. The pill then opens its own
// `live` port and asks for variants; only the worker holds the account's token, so every request to the server goes
// from here and the pill hears only what the server drew. Live is there when the browser is signed in with Pro, the
// server offers Live, and the grant holds `live:generate`.
const FILES = ['sanitize', 'edits', 'capture', 'render', 'checks', 'pill'].map((f) => `account/live/${f}.js`);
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
export async function* drawVariants({ action, ask, pick }, { request, signal }) {
  const body = { action, ask, label: pick.label, url: pick.url, html: pick.html, css: pick.css };
  yield* events(await request('/live/variants', body, signal).catch(() => null));
}

/** One variant drawn again with the check's `reasons`: the same events, for that variant alone. */
export async function* redrawVariant({ pick, variant, receipt, reasons, previous }, { request, signal }) {
  yield* events(await request('/live/redraw', { pick, variant, receipt, reasons, previous }, signal).catch(() => null));
}

/**
 * The kept variant, sent on for the person's coding agent. The route is not settled yet (REN-2536): this is its one
 * place. `{ ok }`.
 */
async function sendKept({ pick, variant, receipt }, request) {
  const answer = await request('/live/keep', { pick, variant, receipt }).catch(() => null);
  return { ok: Boolean(answer?.ok) };
}

/** Puts Live into the tab `tabId`, once: a second start only shows the pill again, so a shown variant is never stranded. */
async function inject(tabId) {
  const tab = await chrome.tabs.get(tabId).catch(() => null);
  if (!/^https?:\/\//.test(tab?.url ?? '')) return false;
  const target = { tabId };
  const [{ result: there } = {}] = await chrome.scripting.executeScript({ target, func: () => Boolean(globalThis.ImpeccableLive?.pill) });
  if (there) await chrome.scripting.executeScript({ target, func: () => globalThis.ImpeccableLive.pill.start() });
  else await chrome.scripting.executeScript({ target, files: FILES });
  return true;
}

/** Answers Live's two ports: the side panel's start, and the pill's draws in a tab Live was put into. */
export function serveLive({ session, chosen, panel }) {
  // The tabs Live was put into, kept for the browser session so a worker Chrome restarts still knows them.
  const tabs = {
    async has(tabId) { return ((await chrome.storage.session.get('liveTabs').catch(() => ({}))).liveTabs ?? []).includes(tabId); },
    async add(tabId) {
      const kept = (await chrome.storage.session.get('liveTabs').catch(() => ({}))).liveTabs ?? [];
      if (!kept.includes(tabId)) await chrome.storage.session.set({ liveTabs: [...kept, tabId].slice(-50) }).catch(() => undefined);
    },
  };
  const request = (path, body, signal) => session.live(path, body, signal);
  const ready = async () => { await chosen; return (await liveState(session)) === 'ready'; };

  function fromPanel(port) {
    port.onMessage.addListener(async (message) => {
      const tabId = message?.start;
      const ok = Number.isInteger(tabId) && (await ready()) && (await inject(tabId).catch(() => false));
      if (ok) await tabs.add(tabId);
      try { port.postMessage({ started: ok }); } catch { /* the panel closed */ }
    });
  }

  function fromPill(port, tabId) {
    const post = (message) => { try { port.postMessage(message); } catch { /* the tab went */ } };
    let draws = new Set();
    let pick = null;
    let receipts = new Map();
    let redrawn = new Set();
    let noMore = false;
    const stop = () => { for (const one of draws) one.abort(); draws = new Set(); };
    const run = async (stream, tag = {}) => {
      const controller = new AbortController();
      draws.add(controller);
      try {
        for await (const event of stream(controller.signal)) {
          if (controller.signal.aborted) return;
          if (event.pick) pick = event.pick;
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
      if (message?.stop) { stop(); return; }
      const refused = !(await tabs.has(tabId)) ? 'failed' : !(await ready()) ? 'not-pro' : null;
      if (refused) {
        const tag = message?.redraw ? { redraw: message.redraw.variant, draw: message.redraw.id } : { draw: message?.draw?.id };
        post(message?.snap ? { snap: null } : message?.keep ? { kept: false } : { ...tag, failed: refused });
        return;
      }
      // The tab as it looks before any variant shows, for Compare: only for a tab Live was put into.
      if (message?.snap) {
        const tab = await chrome.tabs.get(tabId).catch(() => null);
        post({ snap: tab ? await chrome.tabs.captureVisibleTab(tab.windowId, { format: 'png' }).catch(() => null) : null });
        return;
      }
      if (message?.draw) {
        stop();
        pick = null; receipts = new Map(); redrawn = new Set(); noMore = false;
        const { action, ask, pick: picked, id } = message.draw;
        await run((signal) => drawVariants({ action, ask, pick: picked }, { request, signal }), { draw: id });
      } else if (message?.redraw) {
        const { variant, reasons, previous, id } = message.redraw;
        // One redraw a variant at most, and none after the server said no more.
        if (!pick || noMore || redrawn.has(variant) || !receipts.has(variant)) { post({ redraw: variant, draw: id, failed: 'too-many' }); return; }
        redrawn.add(variant);
        await run((signal) => redrawVariant({ pick, variant, receipt: receipts.get(variant), reasons, previous }, { request, signal }), { redraw: variant, draw: id });
      } else if (message?.keep) {
        const { variant } = message.keep;
        post({ kept: pick && receipts.has(variant) ? (await sendKept({ pick, variant, receipt: receipts.get(variant) }, request)).ok : false });
      }
    });
    port.onDisconnect.addListener(stop);
  }

  chrome.runtime.onConnect.addListener((port) => {
    if (port.name !== 'live') return;
    const sender = port.sender;
    if (sender?.id !== chrome.runtime.id) { port.disconnect(); return; }
    if (!sender.tab && typeof sender.url === 'string' && sender.url.startsWith(panel)) fromPanel(port);
    else if (Number.isInteger(sender.tab?.id) && sender.frameId === 0) fromPill(port, sender.tab.id);
    else port.disconnect();
  });
}
