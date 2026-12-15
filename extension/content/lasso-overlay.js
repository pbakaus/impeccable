// Lasso & Speak overlay: circle or drag a region on any page, snap to the
// underlying element with a valid escaped unique CSS selector, and attach a
// spoken (Web Speech API) or typed instruction without ever reading secret or
// form field values.
//
// Injected programmatically via chrome.scripting.executeScript (no manifest edits).
// Uses one host element with a closed shadow root. Sets globalThis.__impeccableLasso.
(() => {
  if (globalThis.__impeccableLasso) return;

  const SECRET_AUTOCOMPLETE_RE = /\b(?:current-password|new-password|one-time-code|cc-number|cc-csc|cc-exp|cc-exp-month|cc-exp-year|cc-name)\b/i;
  const SECRET_ATTR_RE = /(?:passw|passwd|secret|token|apikey|api[_-]?key|cvv|cvc|ssn|otp|2fa|auth[_-]?code|credit[_-]?card)/i;
  const EMAIL_RE = /\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g;
  const CARD_RE = /\b(?:\d[ -]?){13,19}\b/g;
  const BEARER_RE = /\b(?:Bearer\s+[A-Za-z0-9._-]+|sk-[A-Za-z0-9_-]{12,}|gh[pousr]_[A-Za-z0-9_]{16,})\b/gi;
  const FORM_TAGS = new Set(['INPUT', 'TEXTAREA', 'SELECT']);
  const OWN_TAGS = new Set(['IMPECCABLE-LASSO', 'IMPECCABLE-WIPE', 'IMPECCABLE-VIEWS']);

  let host = null;
  let root = null;
  let boxEl = null;
  let snapEl = null;
  let composerEl = null;
  let inputEl = null;
  let micBtn = null;
  let active = false;
  let dragging = false;
  let startPt = null;
  let lassoRect = null;
  let pickedTarget = null;
  let recognition = null;
  let resolveWait = null;

  function cssEsc(s) {
    if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') return CSS.escape(s);
    return String(s).replace(/([^a-zA-Z0-9_-])/g, '\\$1');
  }

  function isOwnElement(el) {
    let cur = el;
    while (cur && cur.nodeType === 1) {
      if (OWN_TAGS.has(cur.tagName)) return true;
      const cls = typeof cur.className === 'string' ? cur.className : '';
      if (/\bimpeccable-(?:overlay|views|wipe|lasso|spotlight-backdrop)\b/.test(cls)) return true;
      cur = cur.parentElement;
    }
    return false;
  }

  /**
   * Whether an element is or lives inside a secret / credential / payment field.
   * Never reads `.value` from any form control.
   */
  function isSecretField(el) {
    let cur = el;
    while (cur && cur.nodeType === 1) {
      if (cur.tagName === 'INPUT') {
        const type = String(cur.getAttribute('type') || 'text').toLowerCase();
        if (type === 'password' || type === 'hidden') return true;
      }
      const ac = String(cur.getAttribute('autocomplete') || '');
      if (SECRET_AUTOCOMPLETE_RE.test(ac)) return true;
      if (cur.hasAttribute('data-sensitive') || cur.getAttribute('data-impeccable-secret') === '1') return true;
      const ident = `${cur.id || ''} ${cur.getAttribute('name') || ''} ${cur.getAttribute('aria-label') || ''}`;
      if (FORM_TAGS.has(cur.tagName) && SECRET_ATTR_RE.test(ident)) return true;
      cur = cur.parentElement;
    }
    return false;
  }

  /** Scrub common PII/token patterns before any label or note leaves the page. */
  function scrubText(raw, maxLen = 80) {
    return String(raw || '')
      .replace(BEARER_RE, '[redacted]')
      .replace(EMAIL_RE, '[redacted-email]')
      .replace(CARD_RE, '[redacted-number]')
      .replace(/\s+/g, ' ')
      .trim()
      .slice(0, maxLen);
  }

  /**
   * Read a safe human label for an element: aria-label or alt only for form
   * controls (never `.value`), never any text from a secret field.
   */
  function safeLabel(el) {
    if (!el || el.nodeType !== 1 || isSecretField(el)) return '';
    const aria = el.getAttribute('aria-label');
    if (aria && aria.trim()) return scrubText(aria);
    const alt = el.getAttribute('alt');
    if (alt && alt.trim()) return scrubText(alt);
    if (FORM_TAGS.has(el.tagName)) return '';
    // Collect direct non-secret text only (never descends into inputs or secret fields).
    let direct = '';
    for (const n of el.childNodes) {
      if (n.nodeType === 3 && n.nodeValue && n.nodeValue.trim()) {
        direct += n.nodeValue.trim() + ' ';
      }
    }
    return scrubText(direct);
  }

  function isUnique(selector) {
    try { return document.querySelectorAll(selector).length === 1; } catch { return false; }
  }

  /** Build a valid, escaped, uniquely-resolvable CSS selector for `el`. */
  function uniqueSelector(el) {
    if (!el || el.nodeType !== 1) return 'body';
    if (el.id && !SECRET_ATTR_RE.test(el.id)) {
      const idSel = '#' + cssEsc(el.id);
      if (isUnique(idSel)) return idSel;
    }
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1 && cur.tagName !== 'HTML') {
      const tag = cur.tagName.toLowerCase();
      const idSel = cur.id && !SECRET_ATTR_RE.test(cur.id) ? '#' + cssEsc(cur.id) : null;
      if (idSel && isUnique(idSel)) {
        parts.unshift(idSel);
        const cand = parts.join(' > ');
        if (isUnique(cand)) return cand;
      } else {
        const classes = typeof cur.className === 'string'
          ? cur.className.trim().split(/\s+/).filter(Boolean).slice(0, 2).map((c) => '.' + cssEsc(c)).join('')
          : '';
        let part = tag + classes;
        if (cur.parentElement) {
          const same = Array.from(cur.parentElement.children).filter((ch) => ch.tagName === cur.tagName);
          if (same.length > 1) part += `:nth-of-type(${same.indexOf(cur) + 1})`;
        }
        parts.unshift(part);
        const cand = parts.join(' > ');
        if (isUnique(cand)) return cand;
      }
      if (tag === 'body') break;
      cur = cur.parentElement;
    }
    return parts.join(' > ') || el.tagName.toLowerCase();
  }

  /** Resolve the best page element matching a viewport lasso rectangle. */
  function resolveElementForRect(rect) {
    const cx = rect.x + rect.width / 2;
    const cy = rect.y + rect.height / 2;
    let candidate = null;
    if (typeof document.elementFromPoint === 'function') {
      candidate = document.elementFromPoint(cx, cy);
    }
    if (!candidate || isOwnElement(candidate)) candidate = document.body;
    // Walk up if the user dragged a region larger than a tiny child leaf.
    let cur = candidate;
    while (cur && cur !== document.body && cur.parentElement) {
      const r = cur.getBoundingClientRect();
      if (r.width >= rect.width * 0.7 && r.height >= rect.height * 0.7) break;
      const pr = cur.parentElement.getBoundingClientRect();
      if (pr.width > Math.max(rect.width * 2.2, innerWidth * 0.92) && pr.height > Math.max(rect.height * 2.2, innerHeight * 0.85)) {
        break;
      }
      cur = cur.parentElement;
    }
    return cur || document.body;
  }

  /** Build the redacted packet for a picked element + user note. */
  function buildPacket(el, rect, note) {
    const secret = isSecretField(el);
    const r = el && el.getBoundingClientRect ? el.getBoundingClientRect() : rect;
    const outRect = {
      x: Math.round(r.x),
      y: Math.round(r.y),
      width: Math.round(r.width),
      height: Math.round(r.height),
    };
    return {
      ok: true,
      selector: uniqueSelector(el),
      tag: el && el.tagName ? el.tagName.toLowerCase() : 'body',
      label: secret ? '' : safeLabel(el),
      secretRedacted: secret,
      rect: outRect,
      lassoRect: {
        x: Math.round(rect.x),
        y: Math.round(rect.y),
        width: Math.round(rect.width),
        height: Math.round(rect.height),
      },
      note: scrubText(note, 500),
    };
  }

  function stopMic() {
    if (recognition) {
      const old = recognition;
      recognition = null;
      old.onresult = null;
      old.onerror = null;
      old.onend = null;
      try { old.stop(); } catch {}
    }
    if (micBtn) {
      micBtn.setAttribute('aria-pressed', 'false');
      micBtn.textContent = 'Speak';
    }
  }

  function toggleMic() {
    if (recognition) {
      stopMic();
      return;
    }
    const SR = globalThis.SpeechRecognition || globalThis.webkitSpeechRecognition;
    if (!SR) return;
    const rec = new SR();
    recognition = rec;
    rec.lang = document.documentElement.lang || 'en-US';
    rec.interimResults = true;
    rec.continuous = false;
    rec.onresult = (ev) => {
      if (recognition !== rec) return;
      let text = '';
      for (let i = 0; i < ev.results.length; i++) {
        text += ev.results[i][0]?.transcript || '';
      }
      if (inputEl && text.trim()) inputEl.value = text.trim();
    };
    rec.onerror = () => { if (recognition === rec) stopMic(); };
    rec.onend = () => { if (recognition === rec) stopMic(); };
    if (micBtn) {
      micBtn.setAttribute('aria-pressed', 'true');
      micBtn.textContent = 'Listening';
    }
    try { rec.start(); } catch { if (recognition === rec) stopMic(); }
  }

  function finish(payload) {
    const cb = resolveWait;
    resolveWait = null;
    clear();
    cb?.(payload);
    if (payload?.ok) {
      try { void Promise.resolve(globalThis.chrome?.runtime?.sendMessage({ action: 'lasso-picked', payload })).catch(() => undefined); } catch {}
    }
  }

  function onKeyDown(e) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      finish({ ok: false, cancelled: true });
    }
  }

  function showComposer(el, rect) {
    pickedTarget = el;
    const er = el.getBoundingClientRect();
    snapEl.style.left = `${er.left}px`;
    snapEl.style.top = `${er.top}px`;
    snapEl.style.width = `${er.width}px`;
    snapEl.style.height = `${er.height}px`;
    snapEl.hidden = false;

    const selLabel = root.getElementById('lasso-sel');
    if (selLabel) selLabel.textContent = uniqueSelector(el);

    composerEl.hidden = false;
    const cr = composerEl.getBoundingClientRect ? composerEl.getBoundingClientRect() : null;
    const margin = 16;
    const formW = cr && cr.width > 0 ? cr.width : Math.min(344, Math.max(0, innerWidth - margin * 2));
    const formH = cr && cr.height > 0 ? cr.height : 160;
    const maxLeft = Math.max(margin, innerWidth - formW - margin);
    const maxTop = Math.max(margin, innerHeight - formH - margin);
    const left = Math.min(maxLeft, Math.max(margin, er.left));
    const top = Math.min(maxTop, Math.max(margin, er.bottom + 12));
    composerEl.style.left = `${left}px`;
    composerEl.style.top = `${top}px`;
    inputEl?.focus();
  }

  function mount() {
    if (host?.isConnected) return;
    host = document.createElement('impeccable-lasso');
    host.className = 'impeccable-overlay impeccable-lasso';
    host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647;cursor:crosshair';
    root = host.attachShadow({ mode: 'closed' });

    const style = document.createElement('style');
    style.textContent = `
      * { box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif; }
      .backdrop { position: fixed; inset: 0; background: rgba(11,9,3,0.14); cursor: crosshair; touch-action: none; }
      .banner {
        position: fixed; top: 14px; left: 50%; transform: translateX(-50%);
        display: flex; align-items: center; gap: 10px; padding: 8px 14px; border-radius: 999px;
        background: #121210; color: #f6f6f4; font-size: 13px; font-weight: 500;
        border: 1px solid rgba(255,186,0,0.6); box-shadow: 0 6px 20px rgba(0,0,0,0.3);
      }
      .lasso-box {
        position: fixed; border: 2px dashed #ffba00; background: rgba(255,186,0,0.12);
        border-radius: 6px; pointer-events: none;
      }
      .snap-box {
        position: fixed; border: 2px solid #ffba00; background: rgba(255,186,0,0.08);
        border-radius: 6px; pointer-events: none;
      }
      .composer {
        position: fixed; width: 344px; max-width: calc(100vw - 32px); max-height: calc(100vh - 32px);
        overflow-y: auto; padding: 12px;
        border-radius: 12px; background: #121210; color: #f6f6f4;
        border: 1px solid #3a3830; box-shadow: 0 12px 32px rgba(0,0,0,0.42);
      }
      .sel { font-family: ui-monospace, "SF Mono", Menlo, monospace; font-size: 12px; color: #ffba00; margin-bottom: 8px; word-break: break-all; }
      .note-input {
        width: 100%; min-height: 44px; padding: 10px 12px; border-radius: 8px;
        border: 1px solid #444138; background: #1c1b17; color: #ffffff; font-size: 14px;
      }
      .note-input:focus-visible, .btn:focus-visible { outline: 2px solid #ffba00; outline-offset: 2px; }
      .row { display: flex; gap: 8px; margin-top: 10px; justify-content: flex-end; }
      .btn {
        min-height: 44px; padding: 0 14px; border-radius: 8px; font-size: 13px; font-weight: 600;
        border: 1px solid #444138; background: #1c1b17; color: #f6f6f4; cursor: pointer;
      }
      .btn-primary { background: #ffba00; color: #0b0903; border-color: #ffba00; }
      .btn[aria-pressed="true"] { background: #b91c1c; color: #ffffff; border-color: #b91c1c; }
    `;

    const backdrop = document.createElement('div');
    backdrop.className = 'backdrop';

    const banner = document.createElement('div');
    banner.className = 'banner';
    banner.textContent = 'Drag to lasso any element or region. Press Esc to cancel.';

    boxEl = document.createElement('div');
    boxEl.className = 'lasso-box';
    boxEl.hidden = true;

    snapEl = document.createElement('div');
    snapEl.className = 'snap-box';
    snapEl.hidden = true;

    composerEl = document.createElement('form');
    composerEl.className = 'composer';
    composerEl.hidden = true;

    const selDiv = document.createElement('div');
    selDiv.className = 'sel';
    selDiv.id = 'lasso-sel';

    inputEl = document.createElement('input');
    inputEl.type = 'text';
    inputEl.className = 'note-input';
    inputEl.placeholder = 'Say or type what to change here...';
    inputEl.setAttribute('aria-label', 'Design change instruction');

    const row = document.createElement('div');
    row.className = 'row';

    const SR = globalThis.SpeechRecognition || globalThis.webkitSpeechRecognition;
    if (SR) {
      micBtn = document.createElement('button');
      micBtn.type = 'button';
      micBtn.className = 'btn';
      micBtn.setAttribute('aria-pressed', 'false');
      micBtn.textContent = 'Speak';
      micBtn.addEventListener('click', (e) => { e.stopPropagation(); toggleMic(); });
      row.appendChild(micBtn);
    }

    const cancelBtn = document.createElement('button');
    cancelBtn.type = 'button';
    cancelBtn.className = 'btn';
    cancelBtn.textContent = 'Cancel';
    cancelBtn.addEventListener('click', (e) => { e.stopPropagation(); finish({ ok: false, cancelled: true }); });

    const sendBtn = document.createElement('button');
    sendBtn.type = 'submit';
    sendBtn.className = 'btn btn-primary';
    sendBtn.textContent = 'Send';

    row.append(cancelBtn, sendBtn);
    composerEl.append(selDiv, inputEl, row);
    composerEl.addEventListener('submit', (e) => {
      e.preventDefault();
      e.stopPropagation();
      const target = pickedTarget || document.body;
      const rect = lassoRect || { x: 0, y: 0, width: 0, height: 0 };
      finish(buildPacket(target, rect, inputEl.value));
    });

    backdrop.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      e.stopPropagation();
      dragging = true;
      composerEl.hidden = true;
      snapEl.hidden = true;
      startPt = { x: e.clientX, y: e.clientY };
      lassoRect = { x: e.clientX, y: e.clientY, width: 1, height: 1 };
      boxEl.style.left = `${e.clientX}px`;
      boxEl.style.top = `${e.clientY}px`;
      boxEl.style.width = '1px';
      boxEl.style.height = '1px';
      boxEl.hidden = false;
    });

    backdrop.addEventListener('pointermove', (e) => {
      if (!dragging || !startPt) return;
      const x = Math.min(startPt.x, e.clientX);
      const y = Math.min(startPt.y, e.clientY);
      const width = Math.max(1, Math.abs(e.clientX - startPt.x));
      const height = Math.max(1, Math.abs(e.clientY - startPt.y));
      lassoRect = { x, y, width, height };
      boxEl.style.left = `${x}px`;
      boxEl.style.top = `${y}px`;
      boxEl.style.width = `${width}px`;
      boxEl.style.height = `${height}px`;
    });

    backdrop.addEventListener('pointercancel', () => {
      if (!dragging) return;
      dragging = false;
      startPt = null;
      lassoRect = null;
      boxEl.hidden = true;
    });

    backdrop.addEventListener('pointerup', (e) => {
      if (!dragging) return;
      dragging = false;
      const rect = lassoRect || { x: e.clientX, y: e.clientY, width: 1, height: 1 };
      // Hide backdrop momentarily so elementFromPoint hits the underlying page node.
      host.style.pointerEvents = 'none';
      backdrop.style.display = 'none';
      const el = resolveElementForRect(rect);
      backdrop.style.display = '';
      host.style.pointerEvents = '';
      showComposer(el, rect);
    });

    root.append(style, backdrop, banner, boxEl, snapEl, composerEl);
    document.documentElement.append(host);
    addEventListener('keydown', onKeyDown, true);
  }

  function start() {
    clear();
    active = true;
    mount();
    return new Promise((resolve) => {
      resolveWait = resolve;
    });
  }

  function clear() {
    const pending = resolveWait;
    resolveWait = null;
    active = false;
    dragging = false;
    startPt = null;
    lassoRect = null;
    pickedTarget = null;
    stopMic();
    removeEventListener('keydown', onKeyDown, true);
    host?.remove();
    host = root = boxEl = snapEl = composerEl = inputEl = micBtn = null;
    pending?.({ ok: false, cancelled: true });
    return { ok: true };
  }

  globalThis.__impeccableLasso = {
    start,
    clear,
    isActive: () => active && !!host?.isConnected,
    // Exposed for deterministic unit testing and panel reuse.
    isSecretField,
    safeLabel,
    scrubText,
    uniqueSelector,
    buildPacket,
  };

  globalThis.chrome?.runtime?.onMessage?.addListener((msg, _sender, reply) => {
    if (msg?.action === 'lasso-start') {
      start().then(reply, () => reply({ ok: false }));
      return true;
    }
    if (msg?.action === 'lasso-clear') {
      reply(clear());
      return false;
    }
    return false;
  });
})();
