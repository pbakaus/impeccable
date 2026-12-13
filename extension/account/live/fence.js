// Live's preview fence (REN-2931), loaded at document_start on loopback apps, top frame only: these window capture
// listeners are then the page's first, so a press on a preview never reaches a page listener added at load, however
// early. Live's render.js says what a preview is (`ImpeccableLive.fence`); until it loads, nothing is stopped.
(() => {
  const EVENTS = ['click', 'auxclick', 'dblclick', 'contextmenu', 'pointerdown', 'pointerup', 'mousedown', 'mouseup',
    'touchstart', 'touchend', 'keydown', 'keyup', 'keypress', 'beforeinput', 'input', 'change', 'focusin', 'focusout', 'submit'];
  let stop = null;
  for (const type of EVENTS) window.addEventListener(type, (e) => stop?.(e), true);
  (globalThis.ImpeccableLive ??= {}).fence = { use: (f) => { stop = f; } };
})();
