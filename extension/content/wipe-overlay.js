// Live Before / After Wipe overlay: lays a captured "Before" screenshot over the
// live polished page with a draggable, keyboard-accessible split divider.
//
// Injected programmatically via chrome.scripting.executeScript (no manifest edits).
// Uses one host element with a closed shadow root so page styles never leak in
// and page scripts cannot reach the overlay. Sets globalThis.__impeccableWipe.
(() => {
  if (globalThis.__impeccableWipe) return;

  const SAFE_IMAGE_RE = /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/=\s]+$/;

  let host = null;
  let root = null;
  let imgEl = null;
  let dividerEl = null;
  let handleEl = null;
  let beforeTag = null;
  let afterTag = null;
  let splitPct = 50;
  let dragging = false;
  let onDismissCb = null;

  function seen() {
    const { scale = 1, offsetLeft: left = 0, offsetTop: top = 0 } = globalThis.visualViewport ?? {};
    return { left, top, width: innerWidth / scale, height: innerHeight / scale };
  }

  function isSafeDataUrl(url) {
    return typeof url === 'string' && SAFE_IMAGE_RE.test(url);
  }

  function clampPct(n) {
    const v = Number(n);
    if (!Number.isFinite(v)) return 50;
    return Math.max(0, Math.min(100, Math.round(v * 10) / 10));
  }

  function positionDivider() {
    if (!dividerEl) return;
    const { left, top, width, height } = seen();
    dividerEl.style.left = `${left + (width * splitPct) / 100}px`;
    dividerEl.style.top = `${top}px`;
    dividerEl.style.height = `${height}px`;
  }

  function applySplit(pct) {
    splitPct = clampPct(pct);
    if (imgEl) {
      imgEl.style.clipPath = `inset(0 ${(100 - splitPct).toFixed(1)}% 0 0)`;
    }
    positionDivider();
    if (handleEl) {
      handleEl.setAttribute('aria-valuenow', String(Math.round(splitPct)));
    }
    if (beforeTag) beforeTag.style.opacity = splitPct < 10 ? '0' : '1';
    if (afterTag) afterTag.style.opacity = splitPct > 90 ? '0' : '1';
  }

  function syncViewport() {
    if (!imgEl) return;
    const { left, top, width, height } = seen();
    imgEl.style.left = `${left}px`;
    imgEl.style.top = `${top}px`;
    imgEl.style.width = `${width}px`;
    imgEl.style.height = `${height}px`;
    positionDivider();
  }

  function onKeyDown(e) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      const cb = onDismissCb;
      clear();
      cb?.('escape');
      return;
    }
    if (!handleEl || root?.activeElement !== handleEl) return;
    const step = e.shiftKey ? 1 : 5;
    if (e.key === 'ArrowLeft') { e.preventDefault(); applySplit(splitPct - step); }
    else if (e.key === 'ArrowRight') { e.preventDefault(); applySplit(splitPct + step); }
    else if (e.key === 'Home') { e.preventDefault(); applySplit(0); }
    else if (e.key === 'End') { e.preventDefault(); applySplit(100); }
  }

  function pctFromClientX(clientX) {
    const { left, width } = seen();
    if (width <= 0) return 50;
    return ((clientX - left) / width) * 100;
  }

  function mount() {
    if (host?.isConnected) return;
    host = document.createElement('impeccable-wipe');
    // Keeps this overlay out of detector scans (content-script.js `OWN`).
    host.className = 'impeccable-overlay impeccable-wipe';
    host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647;pointer-events:none';
    root = host.attachShadow({ mode: 'closed' });

    const style = document.createElement('style');
    style.textContent = `
      * { box-sizing: border-box; font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif; }
      .before-img {
        position: fixed; object-fit: cover; object-position: left top;
        pointer-events: none; user-select: none;
      }
      .divider {
        position: fixed; top: 0; width: 2px; margin-left: -1px;
        background: #ffba00; box-shadow: 0 0 0 1px rgba(11,9,3,0.45);
        pointer-events: none;
      }
      .handle {
        position: absolute; top: 50%; left: 50%; transform: translate(-50%, -50%);
        width: 44px; height: 44px; border-radius: 999px;
        border: 2px solid #0b0903; background: #ffba00; color: #0b0903;
        font-size: 16px; font-weight: 700; line-height: 1;
        display: flex; align-items: center; justify-content: center;
        cursor: ew-resize; pointer-events: auto; touch-action: none;
        box-shadow: 0 4px 16px rgba(0,0,0,0.32);
      }
      .handle:focus-visible, .close-btn:focus-visible {
        outline: 3px solid #ffffff; outline-offset: 2px;
      }
      .pill {
        position: fixed; top: 16px; padding: 6px 12px; border-radius: 999px;
        font-size: 12px; font-weight: 700; letter-spacing: 0.04em; text-transform: uppercase;
        pointer-events: none; transition: opacity 120ms ease;
      }
      .pill-before { left: 16px; background: #121210; color: #f6f6f4; border: 1px solid rgba(255,255,255,0.2); }
      .pill-after { right: 72px; background: #ffba00; color: #0b0903; border: 1px solid #0b0903; }
      .close-btn {
        position: fixed; top: 10px; right: 16px; min-width: 44px; min-height: 44px;
        padding: 0 12px; border-radius: 999px; border: 1px solid rgba(255,255,255,0.25);
        background: #121210; color: #ffffff; font-size: 13px; font-weight: 600;
        cursor: pointer; pointer-events: auto;
      }
      @media (prefers-reduced-motion: reduce) {
        .pill { transition: none; }
      }
    `;

    imgEl = document.createElement('img');
    imgEl.className = 'before-img';
    imgEl.alt = 'Before polish snapshot';

    dividerEl = document.createElement('div');
    dividerEl.className = 'divider';

    handleEl = document.createElement('button');
    handleEl.type = 'button';
    handleEl.className = 'handle';
    handleEl.setAttribute('role', 'slider');
    handleEl.setAttribute('aria-label', 'Before and after comparison split');
    handleEl.setAttribute('aria-valuemin', '0');
    handleEl.setAttribute('aria-valuemax', '100');
    handleEl.setAttribute('aria-valuenow', String(Math.round(splitPct)));
    handleEl.textContent = '\u2194';

    handleEl.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      e.stopPropagation();
      dragging = true;
      handleEl.focus();
      try { handleEl.setPointerCapture(e.pointerId); } catch {}
      applySplit(pctFromClientX(e.clientX));
    });
    handleEl.addEventListener('pointermove', (e) => {
      if (!dragging) return;
      e.preventDefault();
      applySplit(pctFromClientX(e.clientX));
    });
    const endDrag = (e) => {
      if (!dragging) return;
      dragging = false;
      try { handleEl.releasePointerCapture(e.pointerId); } catch {}
    };
    handleEl.addEventListener('pointerup', endDrag);
    handleEl.addEventListener('pointercancel', endDrag);

    dividerEl.appendChild(handleEl);

    beforeTag = document.createElement('div');
    beforeTag.className = 'pill pill-before';
    beforeTag.textContent = 'Before';

    afterTag = document.createElement('div');
    afterTag.className = 'pill pill-after';
    afterTag.textContent = 'After';

    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'close-btn';
    closeBtn.setAttribute('aria-label', 'Close before and after comparison');
    closeBtn.textContent = 'Done';
    closeBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      const cb = onDismissCb;
      clear();
      cb?.('close');
    });

    root.append(style, imgEl, dividerEl, beforeTag, afterTag, closeBtn);
    document.documentElement.append(host);

    addEventListener('keydown', onKeyDown, true);
    addEventListener('resize', syncViewport);
    globalThis.visualViewport?.addEventListener('resize', syncViewport);
    globalThis.visualViewport?.addEventListener('scroll', syncViewport);
  }

  function show(beforeDataUrl, opts = {}) {
    if (!isSafeDataUrl(beforeDataUrl)) {
      return { ok: false, error: 'invalid_image_data_url' };
    }
    mount();
    onDismissCb = typeof opts.onDismiss === 'function' ? opts.onDismiss : null;
    if (typeof opts.beforeLabel === 'string' && opts.beforeLabel.trim()) {
      beforeTag.textContent = opts.beforeLabel.trim().slice(0, 24);
    }
    if (typeof opts.afterLabel === 'string' && opts.afterLabel.trim()) {
      afterTag.textContent = opts.afterLabel.trim().slice(0, 24);
    }
    imgEl.src = beforeDataUrl;
    syncViewport();
    applySplit(opts.initialSplit != null ? opts.initialSplit : 50);
    return { ok: true, split: splitPct };
  }

  function setSplit(pct) {
    if (!host?.isConnected) return { ok: false };
    applySplit(pct);
    return { ok: true, split: splitPct };
  }

  function clear() {
    dragging = false;
    onDismissCb = null;
    removeEventListener('keydown', onKeyDown, true);
    removeEventListener('resize', syncViewport);
    globalThis.visualViewport?.removeEventListener('resize', syncViewport);
    globalThis.visualViewport?.removeEventListener('scroll', syncViewport);
    host?.remove();
    host = root = imgEl = dividerEl = handleEl = beforeTag = afterTag = null;
    return { ok: true };
  }

  globalThis.__impeccableWipe = {
    show,
    setSplit,
    clear,
    getSplit: () => splitPct,
    isActive: () => !!host?.isConnected,
    isSafeDataUrl,
  };

  globalThis.chrome?.runtime?.onMessage?.addListener((msg, _sender, reply) => {
    if (msg?.action === 'wipe-show') { reply(show(msg.dataUrl, msg.opts)); return false; }
    if (msg?.action === 'wipe-set') { reply(setSplit(msg.split)); return false; }
    if (msg?.action === 'wipe-clear') { reply(clear()); return false; }
    return false;
  });
})();
