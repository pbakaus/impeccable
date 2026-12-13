// --- browser-bundle/60-offscreen.js ---
// The extension's offscreen document: hosts the WASM core (its own CSP
// allows 'wasm-unsafe-eval'; a page's never has to) and runs the same scan
// the in-page bundle runs, over a page snapshot the content script captured
// (15-snapshot.js -> crates/core/src/browser/snapshot.rs). No rule logic
// here: marshalling, the session protocol, and the visual-contrast IO
// adapter whose every read is a question back to the content script.
//
// Protocol (content script <-> this document, chrome.runtime messages with
// `target: 'impeccable-offscreen'`; each request is answered exactly once):
//
//   { action: 'scan-start', session, snapshot, config }
//       -> { ask: { hitTests: [[x, y]] } }         answer: { hits: [...] }
//       -> { ask: { io: { kind: 'loadImage', src } } }
//                                                answer: { ref, w, h } | null
//       -> { ask: { io: { kind: 'readPixel', ref, plan, px, py } } }
//                                                answer: { data } | { error } | { noContext }
//       -> { stage: 'findings', groups, pageLevel, collapsed, serialized }   answer: {}
//       -> { stage: 'visual', groups, serialized, lazy }           answer: {}
//       -> { done: true }
//       -> { error: message }
//       -> { superseded: true }   (a newer scan-start took the session over)
//   { action: 'scan-continue', session, answer }   (the answer to the last ask/stage)
//   { action: 'analyze-candidate', session, snapshot, candidate, groups, collapsed }
//       -> asks as above, then { result, el, finding, serialized } (el 0 = no addition)
//   { action: 'align', snapshot, facts, page }
//       -> { measurement }   the align instrument's Measurement (document px);
//                             `page` is its Target ({ url, viewport, document })
//       -> { error: message }
//   { action: 'views', dataUrl, width, height }
//       -> { views: [{ kind, dataUrl }] }   the three pixel views of a capture of the visible tab, drawn by the core
//                                           at `width` x `height` CSS px (what the CLI's shot draws), as WebP
//       -> { error: message }
//   { action: 'scores', dataUrl, width, height }
//       -> { cell, cols, rows, scores }   how strongly each part of the same capture stands out (the Heat map): one
//                                           score for each `cell` x `cell` px, row by row, 0 to 255, as base64
//       -> { error: message }
//   { action: 'layout-park', id, snapshot, facts }   (from the agent's tab: its capture for one layout view)
//       -> { ok: true }   held, one at a time, until the view with that `id` takes it
//   { action: 'view', kind, dataUrl, id }   (the agent's `browser_look view`, REN-2053)
//       -> { data, width, height }   `kind` drawn over the picture (a data: URL), at most 1280 px wide, as base64
//                                     JPEG; a layout kind (guides, boxes, gaps) over the capture parked as `id`
//       -> { error: message }
//   { action: 'antipatterns' }        -> the registry slice for the overlay labels
//   { action: 'ping' }                -> { ok: true, ready }
//
// `groups` are `[{ el, findings }]` with snapshot ids; the content script
// maps ids to Elements through the capture it made.

(function () {
  const TARGET = 'impeccable-offscreen';
  const sessions = new Map();

  let corePromise = null;
  function coreReady() {
    if (!corePromise) corePromise = __impeccableLoadCore();
    return corePromise;
  }

  // Coroutine over messages: `ask` answers the pending request with a
  // question and parks until the next 'scan-continue' brings the answer.
  function ask(session, payload) {
    return new Promise((resolve, reject) => {
      const respond = session.respond;
      session.respond = null;
      session.resume = { resolve, reject };
      if (!respond) {
        reject(new Error('session has no pending request'));
        return;
      }
      respond(payload);
    });
  }

  function finish(session, payload) {
    const respond = session.respond;
    session.respond = null;
    if (sessions.get(session.id) === session) sessions.delete(session.id);
    if (respond) respond(payload);
  }

  // The core holds one loaded snapshot at a time, so scans (which park at
  // asks) run one after another; a second tab's scan waits its turn.
  let chain = Promise.resolve();
  function serialized(fn) {
    const run = chain.then(fn, fn);
    chain = run.catch(() => {});
    return run;
  }

  // The visual-contrast IO over the snapshot: the core over the loaded
  // snapshot (hit-test needs answered by the content script between calls),
  // node = snapshot id, images and pixels read by the content script.
  function createOffscreenVisualIO(wasm, session) {
    async function core(fn, ...args) {
      for (;;) {
        const out = wasm[fn](...args);
        if (!wasm.snapshot_has_needs()) return out;
        const needs = JSON.parse(wasm.snapshot_take_needs());
        const facts = await ask(session, { ask: { hitTests: needs.hitTests || [] } });
        wasm.snapshot_add_facts(JSON.stringify(facts || { hits: [] }));
      }
    }
    const media = (id) => JSON.parse(wasm.snapshot_media(id)) || {};
    return {
      core,
      coreSync() { throw new Error('the offscreen adapter is asynchronous'); },
      node: (handle) => handle,
      handle: (id) => id,
      parentOrBody: (id) => wasm.snapshot_parent_or_body(id),
      intrinsicImg(id) { const m = media(id); return [m.nw || m.vw || m.w || 0, m.nh || m.vh || m.h || 0]; },
      intrinsicRaster(id) { const m = media(id); return [m.w || m.vw || 0, m.h || m.vh || 0]; },
      imgSrc(id) { const m = media(id); return m.cur || m.src || ''; },
      loadImage: (src) => ask(session, { ask: { io: { kind: 'loadImage', src } } }),
      readPixel: (ref, plan, px, py) => ask(session, { ask: { io: { kind: 'readPixel', ref, plan, px, py } } }),
      // Scrolling the page from a snapshot is not meaningful; the extension
      // never sets scrollOffscreen, and the lazy pass re-captures instead.
      querySelector: () => null,
      scroll() { const v = JSON.parse(wasm.snapshot_viewport()) || {}; return { x: v.scrollX || 0, y: v.scrollY || 0 }; },
      scrollTo() {},
      scrollIntoView: () => false,
      waitForPaint: () => Promise.resolve(),
    };
  }

  function configJson(config) {
    config = config || {};
    return JSON.stringify({
      extensionMode: true,
      disabledRules: Array.isArray(config.disabledRules) ? config.disabledRules : [],
      disabledValues: Array.isArray(config.disabledValues) ? config.disabledValues : [],
      designSystem: config.designSystem == null ? null : config.designSystem,
      lineLengthMax: config.lineLengthMax == null ? null : config.lineLengthMax,
      skipScan: config.skipScan === true,
      unfoldRepeats: config.unfoldRepeats === true,
    });
  }

  function serialize(wasm, groups) {
    return JSON.parse(wasm.serialize_findings(JSON.stringify(groups)));
  }

  // addVisualContrastResult over id-keyed groups: the two decisions are the
  // core's; this only keeps the map.
  // `collapsed`: snapshot ids a counted finding speaks for (` (and N
  // more)`), which the visual pass treats as reported.
  function addVisualContrastResult(wasm, groups, result, collapsed = []) {
    const elId = wasm.visual_contrast_result_el(JSON.stringify(result));
    if (!elId) return 0;
    if (collapsed.includes(elId)) return 0;
    let group = groups.find(g => g.el === elId);
    const existing = group ? group.findings : [];
    const finding = JSON.parse(wasm.visual_contrast_result_finding(elId, JSON.stringify(existing), JSON.stringify(result)));
    if (!finding) return 0;
    if (group) group.findings.push(finding);
    else groups.push({ el: elId, findings: [finding] });
    return elId;
  }

  async function runScan(session, msg) {
    const wasm = await coreReady();
    const n = wasm.snapshot_load(msg.snapshot);
    if (n === 0xFFFFFFFF) throw new Error('snapshot did not parse');
    const config = msg.config || {};
    const IO = createOffscreenVisualIO(wasm, session);
    const vc = createVisualContrast(IO);
    const t0 = performance.now();
    const collected = JSON.parse(await IO.core('collect_browser_findings', configJson(config)));
    const groups = collected.groups;
    const collapsed = Array.isArray(collected.collapsed) ? collected.collapsed : [];
    const stats = { elements: n, coreMs: performance.now() - t0, unknownStyleProps: JSON.parse(wasm.snapshot_unknown_style_props()) };
    await ask(session, {
      stage: 'findings',
      groups,
      pageLevel: collected.pageLevel,
      collapsed,
      serialized: serialize(wasm, groups),
      stats,
    });
    const options = config;
    // An ignoreFiles-waived page (config.skipScan) answers every stage empty:
    // the core already emptied the collect pass, and the visual pass would
    // repopulate it, so it is skipped with everything else (mirrors
    // skipScanActive() in 50-scan.js; offscreen is always extension mode).
    if (config.skipScan !== true && __visualContrastMode(options, config) !== false) {
      const resolved = __visualContrastOptions(options, config);
      if (__visualContrastMode(options, config) === 'image-only') resolved.imageOnly = true;
      const analyses = await vc.analyzeVisualContrast(resolved);
      const added = [];
      for (const result of analyses) {
        const el = addVisualContrastResult(wasm, groups, result, collapsed);
        if (el) added.push(el);
      }
      const lazy = (resolved.visualContrastLazy === false || resolved.scrollOffscreen !== false)
        ? []
        : __lazyVisualContrastCandidates(analyses);
      await ask(session, {
        stage: 'visual',
        groups,
        added,
        analyses,
        serialized: serialize(wasm, groups),
        lazy,
        stats: { visualMs: performance.now() - t0 - stats.coreMs },
      });
    }
    wasm.snapshot_clear();
    finish(session, { done: true });
  }

  async function runCandidate(session, msg) {
    const wasm = await coreReady();
    const n = wasm.snapshot_load(msg.snapshot);
    if (n === 0xFFFFFFFF) throw new Error('snapshot did not parse');
    const IO = createOffscreenVisualIO(wasm, session);
    const vc = createVisualContrast(IO);
    const groups = Array.isArray(msg.groups) ? msg.groups : [];
    const result = await vc.analyzeVisualContrastCandidate(msg.candidate);
    const el = addVisualContrastResult(wasm, groups, result, Array.isArray(msg.collapsed) ? msg.collapsed : []);
    const out = { result, el, groups, serialized: el ? serialize(wasm, groups) : null };
    wasm.snapshot_clear();
    finish(session, out);
  }

  // The align instrument over one capture: no asks, so no session. It runs
  // on the scans' chain because the core holds one snapshot at a time.
  // An instrument (`align` or `optical`) over one capture and its geometry facts; `selector`, inside a pick alone.
  async function runInstrument(msg) {
    const wasm = await coreReady();
    if (wasm.snapshot_load(msg.snapshot) === 0xFFFFFFFF) throw new Error('snapshot did not parse');
    try {
      const out = JSON.parse(wasm.measure_instrument_json(String(msg.instrument), JSON.stringify(msg.facts || {}), JSON.stringify(msg.page || {}), typeof msg.selector === 'string' ? msg.selector : ''));
      if (out.error) throw new Error(out.error);
      return { measurement: out };
    } finally {
      wasm.snapshot_clear();
    }
  }

  // The pixel views of one capture (REN-2750's Views lens), at CSS size: a 2x capture would cost four times the work
  // for detail the panel's thumbnails and the page's own size never show.
  // Mirror and gray stay the CLI's alone: blind on 10 pages with known issues, neither showed one the others did not
  // (REN-2750, Paul's call).
  const VIEWS = ['squint', 'notan', 'weight'];
  async function atCssSize(msg) {
    const width = Math.round(msg.width);
    const height = Math.round(msg.height);
    if (!(width > 0 && height > 0)) throw new Error('no size to draw at');
    const shot = await createImageBitmap(await (await fetch(msg.dataUrl)).blob());
    const canvas = new OffscreenCanvas(width, height);
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    ctx.drawImage(shot, 0, 0, width, height);
    shot.close();
    return { width, height, canvas, ctx, rgba: ctx.getImageData(0, 0, width, height).data };
  }
  async function runViews(msg) {
    const wasm = await coreReady();
    const { width, height, canvas, ctx, rgba } = await atCssSize(msg);
    const views = [];
    for (const kind of VIEWS) {
      const drawn = wasm.pixel_view(kind, width, height, rgba);
      if (drawn.length !== rgba.length) throw new Error(`the ${kind} view did not draw`);
      ctx.putImageData(new ImageData(new Uint8ClampedArray(drawn.buffer, drawn.byteOffset, drawn.length), width, height), 0, 0);
      const blob = await canvas.convertToBlob({ type: 'image/webp', quality: 0.86 });
      const dataUrl = await new Promise((done, fail) => { const r = new FileReader(); r.onload = () => done(r.result); r.onerror = fail; r.readAsDataURL(blob); });
      views.push({ kind, dataUrl });
    }
    return { views };
  }
  async function runScores(msg) {
    const wasm = await coreReady();
    const { width, height, rgba } = await atCssSize(msg);
    const out = wasm.weight_scores_json(width, height, rgba);
    if (!out) throw new Error('no scores');
    return JSON.parse(out);
  }

  // One view of a picture of the agent's tab (REN-2053, `browser_look view`): what the CLI's `shot --view` draws, at
  // most VIEW_MAX px wide. A layout view draws over the capture its tab parked under `id` (`layout-park`); one is
  // parked at a time, and taken by the view that asked for it.
  const VIEW_MAX = 1280;
  const LAYOUT = ['guides', 'boxes', 'gaps'];
  let parked = null;
  async function runView(msg) {
    const wasm = await coreReady();
    const layout = LAYOUT.includes(msg.kind);
    if (!layout && !VIEWS.includes(msg.kind)) throw new Error(`no view ${String(msg.kind).slice(0, 30)}`);
    const held = layout && parked?.id === msg.id ? parked : null;
    if (layout) parked = null;
    if (layout && !held) throw new Error('no capture for this view');
    // The picture the worker took, never an address to load.
    if (!/^data:image\/(png|jpeg);base64,/.test(String(msg.dataUrl))) throw new Error('no picture');
    const shot = await createImageBitmap(await (await fetch(msg.dataUrl)).blob());
    const width = Math.min(shot.width, VIEW_MAX);
    const height = Math.max(1, Math.round((shot.height * width) / shot.width));
    const canvas = new OffscreenCanvas(width, height);
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    ctx.drawImage(shot, 0, 0, width, height);
    shot.close();
    const rgba = ctx.getImageData(0, 0, width, height).data;
    let drawn;
    if (!layout) drawn = wasm.pixel_view(msg.kind, width, height, rgba);
    else {
      if (wasm.snapshot_load(held.snapshot) === 0xFFFFFFFF) throw new Error('snapshot did not parse');
      try {
        drawn = wasm.layout_view(msg.kind, width, height, rgba, JSON.stringify(held.facts || {}));
      } finally {
        wasm.snapshot_clear();
      }
    }
    if (drawn.length !== rgba.length) throw new Error(`the ${msg.kind} view did not draw`);
    ctx.putImageData(new ImageData(new Uint8ClampedArray(drawn.buffer, drawn.byteOffset, drawn.length), width, height), 0, 0);
    const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: 'image/jpeg', quality: 0.85 })).arrayBuffer());
    let binary = '';
    for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    return { data: btoa(binary), width, height };
  }

  function cancelSession(session) {
    if (!session) return;
    session.superseded = true;
    if (session.resume) session.resume.reject(new Error('superseded'));
    if (session.respond) {
      try { session.respond({ superseded: true }); } catch { /* channel gone */ }
    }
    session.respond = null;
    if (sessions.get(session.id) === session) sessions.delete(session.id);
  }

  chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
    if (!msg || msg.target !== TARGET) return false;
    if (msg.action === 'ping') {
      coreReady().then(() => sendResponse({ ok: true, ready: true }), (err) => sendResponse({ ok: false, error: err?.message || String(err) }));
      return true;
    }
    if (msg.action === 'antipatterns') {
      coreReady().then((wasm) => sendResponse({ antipatterns: JSON.parse(wasm.antipatterns_json()) }), (err) => sendResponse({ error: err?.message || String(err) }));
      return true;
    }
    if (msg.action === 'measure') {
      serialized(() => runInstrument(msg)).then(sendResponse, (err) => sendResponse({ error: err?.message || String(err) }));
      return true;
    }
    if (msg.action === 'layout-park') {
      parked = { id: String(msg.id), snapshot: msg.snapshot, facts: msg.facts };
      sendResponse({ ok: true });
      return false;
    }
    if (msg.action === 'view') {
      serialized(() => runView(msg)).then(sendResponse, (err) => sendResponse({ error: err?.message || String(err) }));
      return true;
    }
    if (msg.action === 'views') {
      runViews(msg).then(sendResponse, (err) => sendResponse({ error: err?.message || String(err) }));
      return true;
    }
    if (msg.action === 'scores') {
      runScores(msg).then(sendResponse, (err) => sendResponse({ error: err?.message || String(err) }));
      return true;
    }
    if (msg.action === 'scan-cancel' || msg.action === 'scan-cancel-tab') {
      if (msg.action === 'scan-cancel') cancelSession(sessions.get(msg.session));
      else if (Number.isInteger(msg.tabId)) {
        for (const session of sessions.values()) {
          if (session.tabId === msg.tabId) cancelSession(session);
        }
      }
      sendResponse({ ok: true });
      return false;
    }
    if (msg.action === 'scan-start' || msg.action === 'analyze-candidate') {
      cancelSession(sessions.get(msg.session));
      const session = { id: msg.session, tabId: sender.tab?.id, respond: sendResponse, resume: null, superseded: false };
      sessions.set(msg.session, session);
      const run = msg.action === 'scan-start' ? runScan : runCandidate;
      serialized(() => {
        if (session.superseded) return;
        return run(session, msg);
      }).catch((err) => {
        if (err && err.message === 'superseded') return;
        finish(session, { error: err?.message || String(err) });
      });
      return true;
    }
    if (msg.action === 'scan-continue') {
      const session = sessions.get(msg.session);
      if (!session || !session.resume) {
        sendResponse({ error: 'no such session' });
        return false;
      }
      session.respond = sendResponse;
      const resume = session.resume;
      session.resume = null;
      resume.resolve(msg.answer);
      return true;
    }
    return false;
  });
})();
