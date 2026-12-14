/**
 * Impeccable extension - Content Script
 *
 * Runs in the tab's isolated world with two generated companions injected
 * before it (detector/snapshot.js, detector/overlay.js). A scan is:
 *
 *   1. capture a snapshot of the page (measurement only, snapshot.js);
 *   2. hand it to the offscreen document, where the WebAssembly rule core
 *      runs the same rules the in-page bundle runs (detector/core.js); the
 *      core asks back for what a snapshot cannot hold — hit tests, image
 *      pixels — and this script answers from the live page;
 *   3. draw the findings it returns (overlay.js) and report them to the
 *      service worker exactly as before (`findings`, `overlays-toggled`).
 *      Findings about the whole page draw nothing here: they are in the
 *      findings list alone (shared/findings-list.js).
 *
 * The align instrument (`align`) is the same trip without asks: a capture
 * plus its geometry facts (snapshot.js `instrumentFacts`) to the offscreen
 * core, the Measurement back to the worker. It draws nothing.
 *
 * No rule logic lives in this world, so the page's Content-Security-Policy
 * (which gates WebAssembly in every world an extension can reach) does not
 * matter: github.com scans like any other page.
 *
 * Wrapped in an IIFE with an idempotency flag so re-injection (via
 * chrome.scripting.executeScript) is a no-op and doesn't cause:
 *   - SyntaxError: Identifier 'foo' has already been declared
 *   - Duplicate event listeners accumulating over time
 */
(function () {
  if (window.__IMPECCABLE_CS_LOADED__) return;
  window.__IMPECCABLE_CS_LOADED__ = true;

  const OFFSCREEN = 'impeccable-offscreen';
  const snapshot = window.__impeccableSnapshot;
  const createOverlay = window.__impeccableCreateOverlay;
  // A page prefix plus a unique ID per driver run keeps late continuations
  // from answering a replacement session. Cancellation releases the core queue.
  const sessionId = `tab-${Math.random().toString(36).slice(2)}`;
  const candidateSessionId = `${sessionId}-lazy`;
  let sessionSequence = 0;
  const activeSessions = new Set();

  let injected = false;      // a scan has produced findings on this page
  let ui = null;
  let uiPromise = null;
  let scanGeneration = 0;
  let scanId = null;
  let scanUrl = '';
  let capture = null;        // the last capture (elements by snapshot id)
  let visualIO = null;
  const groupMap = new Map(); // Element -> findings[]
  let lazyObserver = null;
  // Measurements of the last scan (snapshot size, core time, ask rounds),
  // reported alongside the findings for diagnostics.
  let lastStats = null;

  const send = (msg) => chrome.runtime.sendMessage({ target: OFFSCREEN, ...msg });
  const cancelScans = () => {
    const sessions = [...activeSessions];
    activeSessions.clear();
    return Promise.all(sessions.map(session => send({ action: 'scan-cancel', session })));
  };

  function reportError(err) {
    chrome.runtime.sendMessage({
      action: 'detector-error',
      scanId,
      message: err?.message || String(err),
    }).catch(() => {});
  }

  async function ensureUI() {
    if (ui) return ui;
    if (!uiPromise) {
      uiPromise = send({ action: 'antipatterns' }).then((r) => {
        if (!r || r.error) throw new Error(r?.error || 'rule registry unavailable');
        ui = createOverlay({ extensionMode: true, antipatterns: r.antipatterns });
        return ui;
      });
      uiPromise.catch(() => { uiPromise = null; });
    }
    return uiPromise;
  }

  // Answer one of the core's questions from the live page.
  async function answer(askMsg) {
    if (askMsg.hitTests) return snapshot.answer(askMsg, capture);
    const io = askMsg.io;
    if (io && io.kind === 'loadImage') return visualIO.loadImage(io.src);
    if (io && io.kind === 'readPixel') return visualIO.readPixel(io.ref, io.plan, io.px, io.py);
    return null;
  }

  function elementOf(id) {
    return capture ? capture.elements[id] || null : null;
  }

  // Elements a counted finding speaks for (` (and N more)`), which the
  // visual pass treats as reported; kept as elements so a later capture's
  // ids can name them.
  let collapsedEls = [];

  function setGroups(groups, serialized) {
    groupMap.clear();
    for (const g of groups) {
      const el = elementOf(g.el);
      if (el) groupMap.set(el, g.findings);
    }
    nameGroups(groups, serialized);
  }

  /** Each finding as the panel has it, `[selector, type, detail]`: the core serializes its groups in their order. */
  const named = new WeakMap();
  function nameGroups(groups, serialized) {
    groups.forEach((g, i) => {
      const item = serialized?.[i];
      const el = elementOf(g.el);
      if (item && el) item.place = placeOf(el);
      g.findings.forEach((finding, n) => {
        const said = item?.findings?.[n];
        if (said) named.set(finding, [item.selector, said.type, said.detail]);
      });
    });
  }
  /**
   * Where an element is, without its classes, which its selector has and a page may change as it loads: its tag and its turn
   * among its kind, up to the root, and its own words. By it the panel knows a removed finding again (issue-cards.js
   * `removed`), Align check's too (content/align-overlay.js `missOf`).
   */
  function placeOf(el) {
    const path = [];
    for (let at = el; at; at = at.parentElement ?? at.getRootNode().host) {
      const kin = [...(at.parentNode?.children ?? [])].filter((other) => other.localName === at.localName && !isOwn(other));
      path.push(`${at.localName} ${kin.indexOf(at)}`);
    }
    const words = [...el.childNodes].filter((node) => node.nodeType === 3).map((node) => node.data).join(' ').replace(/\s+/g, ' ').trim();
    return `${path.join(' ')} ${words.slice(0, 80)}`;
  }
  window.__impeccablePlaceOf = placeOf;

  function groupsForCapture(cap) {
    const out = [];
    for (const [el, findings] of groupMap) {
      const id = snapshot.idOf(el, cap);
      if (id) out.push({ el: id, findings });
    }
    return out;
  }

  function postFindings(serialized, scanComplete = false) {
    chrome.runtime.sendMessage({
      action: 'findings',
      scanId,
      url: scanUrl,
      scanComplete,
      findings: serialized,
      count: serialized.length,
      stats: lastStats,
    }).catch(() => {});
  }

  function drawGroups(groups, onlyIds) {
    for (const g of groups) {
      if (onlyIds && !onlyIds.includes(g.el)) continue;
      const el = elementOf(g.el);
      if (el) draw(el, g.findings);
    }
  }

  // While Slop check's cards are open in the side panel (popup/popup.js `tellPage`), the findings taken off its list, by
  // their names; null otherwise. Then those have no outline, a label keeps its finding's name, and a finding pointed at here
  // opens its card there (`point`), in place of overlay.js's own hover, which turns the label into its details.
  let without = null;
  const listed = (findings, off = without) => (off ? findings.filter((finding) => !off.has(JSON.stringify(named.get(finding)))) : findings);
  function draw(el, findings) {
    if (el === document.body || el === document.documentElement) return;
    const left = listed(findings);
    if (left.length) ui.highlight(el, left);
    else if (el._impeccableOverlay) el._impeccableOverlay.style.visibility = 'hidden';
    if (without) el._impeccableOverlay?._cleanup();
  }
  function setCards(next) {
    const was = without;
    without = next;
    if (!ui || (!was && !next)) return;
    if (!next) point(null);
    for (const [el, findings] of groupMap) {
      const outline = el._impeccableOverlay;
      // Drawn again only where something changes, so the first scan's outlines still come in one after another.
      const same = next && listed(findings, was).length === listed(findings).length && (was || !outline?.classList.contains('impeccable-hover'));
      if (same) outline?._cleanup?.(); else draw(el, findings);
    }
  }

  /** The finding pointed at: its outline, and the one of its findings that its label shows. */
  let pointed = null;
  const inside = (box, { clientX: x, clientY: y }) => !!box?.width && x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
  function outlineAt(event) {
    if (!without || !ui || document.body?.classList.contains('impeccable-hidden')) return null;
    const shown = (outline) => outline?._targetEl && outline.style.visibility !== 'hidden' && outline.style.display !== 'none';
    // Its label, which lets the pointer through, or else the innermost element that has one.
    const labels = ui.overlays.filter((outline) => shown(outline) && inside(outline._labelEl?.getBoundingClientRect(), event));
    if (labels.length) return labels.includes(pointed?.outline) ? pointed.outline : labels.at(-1);
    return event.composedPath().map((node) => node._impeccableOverlay).find(shown) ?? null;
  }
  function point(outline) {
    const el = outline?._targetEl;
    const label = outline?._labelEl;
    const left = listed(groupMap.get(el) ?? []);
    // A label too long for its box shows one name at a time, after its two arrows.
    const name = label?.childElementCount > 1 ? label.lastChild.textContent.replace(/^\u2726 /, '') : null;
    const finding = left.find(({ type }) => (ui.TYPE_LABELS[type] || type) === name) ?? left[0];
    if (pointed?.outline === (finding ? outline : undefined) && pointed?.finding === finding) return;
    if (pointed && pointed.outline !== outline) {
      pointed.outline.classList.remove('impeccable-hover');
      pointed.outline._labelEl.style.background = pointed.ground;
    }
    if (finding && pointed?.outline !== outline) {
      outline.classList.add('impeccable-hover');
      pointed = { outline, ground: label.style.background };
      label.style.background = ''; // the class has its own
    }
    if (finding) pointed.finding = finding; else pointed = null;
    const [selector, type, detail] = named.get(finding) ?? [];
    chrome.runtime.sendMessage({ action: 'page-pointed', selector, type, detail }).catch(() => {});
  }

  function disconnectLazy() {
    if (lazyObserver) {
      lazyObserver.disconnect();
      lazyObserver = null;
    }
  }

  // Elements whose visual contrast stayed unresolved only because they were
  // outside the viewport: re-analyze each when it scrolls into view.
  function scheduleLazy(candidates, generation) {
    disconnectLazy();
    if (!candidates.length || typeof IntersectionObserver === 'undefined') return;
    // Each scan owns its queue and candidate bookkeeping. A blocked old image
    // cannot hold up a replacement scan or delete its resolving markers.
    const lazyPending = new WeakMap();
    const lazyResolving = new WeakSet();
    let queue = Promise.resolve();
    lazyObserver = new IntersectionObserver((entries) => {
      if (generation !== scanGeneration) return;
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const el = entry.target;
        const candidate = lazyPending.get(el);
        if (!candidate || lazyResolving.has(el)) continue;
        lazyObserver?.unobserve(el);
        lazyPending.delete(el);
        lazyResolving.add(el);
        // Capture and merge one candidate at a time: the driver shares capture,
        // visualIO and groupMap, so concurrent candidates would mix snapshots.
        queue = queue.then(async () => {
          if (generation !== scanGeneration) return;
          await waitForPaint();
          await analyzeCandidate(candidate, generation);
        })
          .catch(err => { if (generation === scanGeneration) reportError(err); })
          .finally(() => lazyResolving.delete(el));
      }
    }, { threshold: 0.5 });
    for (const candidate of candidates) {
      let el = null;
      try { el = snapshot.queryAll(candidate.selector)[0] || null; } catch { el = null; }
      if (!el) continue;
      lazyPending.set(el, candidate);
      lazyObserver.observe(el);
    }
  }

  function waitForPaint() {
    return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  }

  // Drive one offscreen session to completion, answering its asks.
  async function drive(startMsg, sid, onStage, generation) {
    if (generation !== scanGeneration) return null;
    sid = `${sid}-${++sessionSequence}`;
    activeSessions.add(sid);
    try {
      let r = await send({ ...startMsg, session: sid });
      for (;;) {
        if (generation !== scanGeneration) return null;
        if (!r) throw new Error('the rule core did not answer');
        if (r.error) throw new Error(r.error);
        if (r.superseded) return null;
        if (r.ask) {
          if (lastStats) {
            if (r.ask.hitTests) { lastStats.rounds += 1; lastStats.hitTests += r.ask.hitTests.length; }
            else if (r.ask.io) lastStats.ioAsks += 1;
          }
          const a = await answer(r.ask);
          if (generation !== scanGeneration) return null;
          r = await send({ action: 'scan-continue', session: sid, answer: a });
          continue;
        }
        if (r.stage) {
          await onStage(r);
          if (generation !== scanGeneration) return null;
          r = await send({ action: 'scan-continue', session: sid, answer: {} });
          continue;
        }
        return r;
      }
    } finally {
      activeSessions.delete(sid);
    }
  }

  async function runScan(config, id) {
    const generation = ++scanGeneration;
    scanId = id;
    await cancelScans();
    if (generation !== scanGeneration) return;
    window.__IMPECCABLE_CONFIG__ = config || {};
    await ensureUI();
    if (generation !== scanGeneration) return;
    disconnectLazy();
    ui.clearOverlays();
    groupMap.clear();
    pointed = null;
    // The spotlight's own cut-out, left on it since the last highlight, would count as the page's clip-path.
    for (const own of document.querySelectorAll?.('.impeccable-spotlight-backdrop') ?? []) own.style.clipPath = '';
    const cap = snapshot.capture({ exclude: isOwn });
    if (cap.error) throw new Error(cap.error);
    scanUrl = location.href;
    lastUrl = pageUrl();
    capture = cap;
    visualIO = snapshot.visualIO(cap);
    lastStats = { elements: cap.stats.elements, bytes: cap.stats.bytes, captureMs: cap.stats.ms, coreMs: null, visualMs: null, rounds: 1, hitTests: 0, ioAsks: 0, unknownStyleProps: [], startedAt: performance.now(), findingsAtMs: null, visualAtMs: null };
    let serialized = [];
    const result = await drive({ action: 'scan-start', snapshot: cap.json, config: config || {} }, sessionId, async (r) => {
      if (generation !== scanGeneration) return;
      if (r.stats) {
        if (r.stats.coreMs !== undefined) lastStats.coreMs = r.stats.coreMs;
        if (r.stats.visualMs !== undefined) lastStats.visualMs = r.stats.visualMs;
        if (r.stats.unknownStyleProps) lastStats.unknownStyleProps = r.stats.unknownStyleProps;
      }
      if (r.serialized) serialized = r.serialized;
      if (r.stage === 'findings') {
        lastStats.findingsAtMs = performance.now() - lastStats.startedAt;
        collapsedEls = (r.collapsed || []).map(elementOf).filter(Boolean);
        setGroups(r.groups, r.serialized);
        drawGroups(r.groups);
        injected = true;
        postFindings(r.serialized);
        setTimeout(() => ui.setFirstScanDone(), 1000);
      } else if (r.stage === 'visual') {
        lastStats.visualAtMs = performance.now() - lastStats.startedAt;
        setGroups(r.groups, r.serialized);
        drawGroups(r.groups, r.added);
        postFindings(r.serialized);
        scheduleLazy(r.lazy || [], generation);
      }
    }, generation);
    // The core can skip the visual stage. Only its final reply establishes
    // completion; partial results remain useful for overlays and counts.
    if (result?.done && generation === scanGeneration) postFindings(serialized, true);
  }

  async function analyzeCandidate(candidate, generation) {
    if (generation !== scanGeneration) return;
    const ready = await chrome.runtime.sendMessage({ action: 'prepare-rule-core', scanId });
    if (generation !== scanGeneration || ready?.superseded) return;
    if (!ready?.ok) throw new Error(ready?.error || 'the rule core did not answer');
    const cap = snapshot.capture({ exclude: isOwn });
    if (cap.error) throw new Error(cap.error);
    const priorCapture = capture;
    const priorIO = visualIO;
    capture = cap;
    visualIO = snapshot.visualIO(cap);
    try {
      const out = await drive({
        action: 'analyze-candidate',
        snapshot: cap.json,
        candidate,
        groups: groupsForCapture(cap),
        collapsed: collapsedEls.map(el => snapshot.idOf(el, cap)).filter(Boolean),
      }, candidateSessionId, async () => {}, generation);
      if (!out || generation !== scanGeneration) return;
      if (out.el) {
        const el = elementOf(out.el);
        const group = out.groups.find(g => g.el === out.el);
        if (el && group) {
          // All of them, as the panel is sent them all again: an element's name may have changed since the scan.
          for (const g of out.groups) { const its = elementOf(g.el); if (its) groupMap.set(its, g.findings); }
          nameGroups(out.groups, out.serialized);
          draw(el, group.findings);
          if (out.serialized) postFindings(out.serialized, true);
        }
      }
    } finally {
      // Later hit-test/pixel asks for the main session (none pending by now)
      // would need the main capture; restore it.
      if (generation === scanGeneration) {
        capture = priorCapture || capture;
        visualIO = priorIO || visualIO;
      }
    }
  }

  // Impeccable's own nodes on the page, never measured as the page's design:
  // the scan's outlines and spotlight backdrop (overlay.js), and the root of
  // the align marks. Not every `impeccable-*` class: overlay.js marks the
  // page's own <body> `impeccable-hidden`.
  const OWN = ['impeccable-overlay', 'impeccable-spotlight-backdrop', 'impeccable-align', 'impeccable-views', 'impeccable-live'];
  const isOwn = (el) => OWN.some((c) => el.classList?.contains(c));

  // The instruments (align, optical): one capture and its geometry facts, read in one
  // synchronous run so nothing scrolls between them, measured by the
  // offscreen core. Its own capture: a running scan's stays untouched.
  // The capture's caps (30,000 elements, 48 MB: snapshot.js) hold for both.
  function captureLayout() {
    const cap = snapshot.capture({ exclude: isOwn });
    if (cap.error) throw new Error(cap.error);
    const facts = snapshot.instrumentFacts(cap);
    if (facts.error) throw new Error(facts.error);
    return { json: cap.json, facts };
  }
  async function runInstrument(instrument, selector) {
    const { json, facts } = captureLayout();
    const root = document.documentElement;
    const page = {
      url: location.href.split(/[?#]/)[0],
      viewport: { w: window.innerWidth, h: window.innerHeight },
      document: { w: root.scrollWidth, h: root.scrollHeight },
    };
    const r = await send({ action: 'measure', instrument, ...(typeof selector === 'string' && selector ? { selector } : {}), snapshot: json, facts, page });
    if (!r) throw new Error('the rule core did not answer');
    if (r.error) throw new Error(r.error);
    return { measurement: r.measurement };
  }
  // The layout views' capture (the agent's `browser_look view`), parked in the offscreen core under the worker's
  // `id` for the picture the worker took: the picture never comes to the page, nor the snapshot to the worker.
  async function parkLayout(id) {
    const { json, facts } = captureLayout();
    // Where the capture was taken: the worker draws it only over a picture of the same screen.
    const at = { x: window.scrollX, y: window.scrollY, w: document.documentElement.clientWidth, h: document.documentElement.clientHeight };
    const r = await send({ action: 'layout-park', id, snapshot: json, facts });
    if (!r?.ok) throw new Error(r?.error || 'the rule core did not answer');
    return { ok: true, at };
  }

  // Slop check's cards (walks/panel/issue-cards.js) light a place in two strengths: `peek` while it is pointed at in the
  // panel, `held` once Show has selected it, until the page is pressed. The spotlight is overlay.js's own, a class on the
  // body (as its `impeccable-hidden`) saying which; the findings list's plain highlight has neither.
  const LIGHTS = ['impeccable-peek', 'impeccable-held'];
  let lightStyle = null;
  let goingUntil = 0;
  function unlight() {
    ui?.unspotlight();
    document.body?.classList.remove(...LIGHTS);
  }
  function light(selector, as) {
    let el = null;
    try { el = snapshot.queryAll(selector)[0]; } catch { /* invalid selector */ }
    if (!ui || !el) { unlight(); return; }
    if (!lightStyle?.isConnected) {
      lightStyle = document.createElement('style');
      lightStyle.textContent = `
        .impeccable-peek .impeccable-spotlight-backdrop { -webkit-backdrop-filter: brightness(0.84); backdrop-filter: brightness(0.84); }
        .impeccable-peek .impeccable-overlay.impeccable-spotlight { outline-width: 2px; }
        .impeccable-held .impeccable-overlay.impeccable-spotlight { outline-width: 3px; }`;
      (document.head || document.documentElement).append(lightStyle);
    }
    for (const name of LIGHTS) document.body.classList.toggle(name, name === `impeccable-${as}`);
    // To the middle of the view, if it is not in view already or the page is still on its way to another.
    const r = el.getBoundingClientRect();
    if (performance.now() < goingUntil || r.top < 12 || r.left < 0 || r.bottom > innerHeight - 12 || r.right > innerWidth) {
      goingUntil = performance.now() + 500;
      el.scrollIntoView({ behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'instant' : 'smooth', block: 'center', inline: 'nearest' });
    }
    // overlay.js would jump there; this script's view of the element says it needn't (the page's own never sees it).
    el.scrollIntoView = () => {};
    try { ui.highlightSelector(selector); } finally { delete el.scrollIntoView; }
  }

  // The scan's outlines shown or put away, whatever they were (overlay.js only switches them). `shown` is this script's own
  // word for it: the class on the page's body can be one that another copy of the extension left there, or gone with the body.
  let shown = true;
  function setOutlines(visible) {
    if (!visible) setCards(null);
    if (!ui && !scanId) return;
    shown = visible;
    if (!visible) unlight();
    document.body?.classList.toggle('impeccable-hidden', !visible);
    chrome.runtime.sendMessage({ action: 'overlays-toggled', visible }).catch(() => {});
  }

  // An update or a reload of the extension leaves the copy before it in the page, cut off from its worker, with its outlines
  // there for good: it takes them along as the next one comes. A copy of another installed Impeccable still has its worker.
  const NEXT = 'impeccable-next-copy';
  document.dispatchEvent(new Event(NEXT));
  document.addEventListener(NEXT, function leave() {
    if (chrome.runtime?.id) return;
    document.removeEventListener(NEXT, leave);
    scanGeneration += 1;
    disconnectLazy();
    without = null;
    ui?.remove();
    document.body?.classList.remove(...LIGHTS);
  });

  // Listen for commands from the service worker
  chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
    if (msg.action === 'measure') {
      runInstrument(msg.instrument, msg.selector).then(sendResponse, (err) => sendResponse({ error: err?.message || String(err) }));
    } else if (msg.action === 'layout') {
      parkLayout(String(msg.id)).then(sendResponse, (err) => sendResponse({ error: err?.message || String(err) }));
    } else if (msg.action === 'scan') {
      const generation = scanGeneration + 1;
      runScan(msg.config || null, msg.scanId).catch((err) => {
        if (generation !== scanGeneration || (err && err.message === 'superseded')) return;
        reportError(err);
      });
      // Said again with each scan: the page may have lost it, and a worker that slept has.
      setOutlines(typeof msg.outlines === 'boolean' ? msg.outlines : shown);
      sendResponse({ ok: true });
    } else if (msg.action === 'set-overlays') {
      setOutlines(msg.visible === true);
      sendResponse({ ok: true });
    } else if (msg.action === 'slop-cards') {
      setCards(new Set(msg.without.map((name) => JSON.stringify(name))));
      sendResponse({ ok: true });
    } else if (msg.action === 'get-scan-id') {
      sendResponse({ scanId });
    } else if (msg.action === 'toggle-overlays') {
      if (ui) {
        shown = ui.toggleOverlays();
        chrome.runtime.sendMessage({ action: 'overlays-toggled', visible: shown }).catch(() => {});
      }
      sendResponse({ ok: true });
    } else if (msg.action === 'highlight') {
      if (msg.as) light(msg.selector, msg.as);
      else if (ui) ui.highlightSelector(msg.selector);
      sendResponse({ ok: true });
    } else if (msg.action === 'reveal') {
      // A click in the findings list: the element to the middle of the view, then outlined.
      try { snapshot.queryAll(msg.selector)[0]?.scrollIntoView({ behavior: 'instant', block: 'center' }); } catch { /* invalid selector */ }
      if (ui) ui.highlightSelector(msg.selector);
      sendResponse({ ok: true });
    } else if (msg.action === 'unhighlight') {
      unlight();
      sendResponse({ ok: true });
    }
    return true;
  });

  // Forward "page is active" signal to the extension when the cursor moves over the page.
  // This is the reliable way to know the person has left the findings list: its own
  // pointerleave events are unreliable on fast cursor movement.
  let lastPageActive = 0;
  document.addEventListener('pointermove', () => {
    const now = Date.now();
    if (now - lastPageActive < 150) return; // throttle
    lastPageActive = now;
    chrome.runtime.sendMessage({ action: 'page-pointer-active' }).catch(() => {});
  }, { passive: true, capture: true });

  // The finding pointed at, for Slop check's cards.
  document.addEventListener('pointermove', (event) => { if (without) point(event.pointerType === 'touch' ? null : outlineAt(event)); }, { passive: true, capture: true });
  document.documentElement?.addEventListener?.('pointerleave', () => { if (without) point(null); });
  // A label's arrows bring its next name.
  document.addEventListener('click', (event) => { if (without && event.target?.closest?.('.impeccable-label')) setTimeout(() => point(pointed?.outline ?? null)); }, { passive: true, capture: true });

  // Pressing the page lets go of the place Show selected.
  document.addEventListener('pointerdown', () => {
    if (!document.body?.classList.contains('impeccable-held')) return;
    unlight();
    chrome.runtime.sendMessage({ action: 'page-pointer-active', pressed: true }).catch(() => {});
  }, { passive: true, capture: true });

  // SPA navigation detection (pushState/replaceState don't fire events, but
  // popstate and hashchange cover back/forward and hash navigation)
  // A move to a section of the same page (#pricing) is not one; an app's own route (#/pricing, #!pricing) is.
  const pageUrl = () => location.href.replace(/#(?![/!]).*$/, '');
  let lastUrl = pageUrl();
  function onPossibleNavigation() {
    if (pageUrl() === lastUrl) return;
    lastUrl = pageUrl();
    if (injected) {
      // Invalidate this run now; the worker assigns the replacement scan ID.
      scanGeneration += 1;
      scanId = null;
      void cancelScans().catch(() => {});
      disconnectLazy();
      // Not when the side panel has already had this page scanned.
      setTimeout(() => { if (!scanId) chrome.runtime.sendMessage({ action: 'scan' }).catch(() => {}); }, 500);
    }
  }
  window.addEventListener('popstate', onPossibleNavigation);
  window.addEventListener('hashchange', onPossibleNavigation);
})();
