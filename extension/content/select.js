// How every check shows one thing on the page: four gold corners and a dark tag while it is pointed at, a solid gold
// outline and a gold tag once it is selected. The gold has a dark edge on both sides, so it holds on any page, on Focus
// check's gray and on a colorful layer. Journeys and the signed-in checks have their own.
//
// `frames(root)` puts the two frames in a shadow root a check already has (focus-overlay.js), which places them itself.
// `layer()` is for a check with none: a host of its own, over everything else, on the page only while a frame shows, whose
// frames follow what they are around. A target is `{ el, name, rect() }`; `rect` answers null when there is nothing to frame.
//
// It never takes a click. A classic script for the content world; sets globalThis.__impeccableSelect.
(() => {
  if (globalThis.__impeccableSelect) return;
  const STYLE = `
    section { position:absolute; left:0; top:0; box-sizing:border-box; pointer-events:none; }
    section[hidden] { display:none; }
    i { position:absolute; box-sizing:border-box; width:18px; height:18px; border:0 solid oklch(84% .19 80.46); filter:drop-shadow(0 0 1px #000) drop-shadow(0 0 1px #000); }
    i:nth-of-type(1) { left:0; top:0; border-width:4px 0 0 4px; } i:nth-of-type(2) { right:0; top:0; border-width:4px 4px 0 0; }
    i:nth-of-type(3) { left:0; bottom:0; border-width:0 0 4px 4px; } i:nth-of-type(4) { right:0; bottom:0; border-width:0 4px 4px 0; }
    .set { border:3px solid oklch(84% .19 80.46); border-radius:5px; box-shadow:0 0 0 1.5px #000, inset 0 0 0 1.5px #000; }
    .set i { display:none; }
    span { position:absolute; left:0; bottom:calc(100% + 5px); box-sizing:border-box; max-width:260px; height:24px; padding:0 8px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; border-radius:5px; background:#171614; color:#fff; font:500 12.5px/24px system-ui, sans-serif; }
    .low span { bottom:auto; top:calc(100% + 5px); }
    .low.tall span { top:8px; margin-left:8px; }
    .set span { background:oklch(84% .19 80.46); color:oklch(14% .018 95); box-shadow:0 0 0 1px #000; }
  `;

  /** A frame around `r`, a box in the window (none: hidden), with `name` over it, held inside the window. */
  function put(mark, r, name) {
    mark.hidden = !r || (!r.width && !r.height);
    if (mark.hidden) return;
    const wide = document.documentElement.clientWidth;
    const x = Math.max(3, r.left - 6);
    const y = Math.max(r.top - 6, r.top < 9 && r.bottom > 40 ? 3 : r.top - 6);
    const w = Math.max(0, Math.min(r.right + 6, wide - 3) - x);
    const h = Math.max(0, r.bottom + 6 - y);
    mark.style.cssText = `width:${w}px;height:${h}px;transform:translate(${x}px,${y}px)`;
    mark.classList.toggle('low', y < 32);
    mark.classList.toggle('tall', y + h + 32 > innerHeight);
    const label = mark.lastChild;
    label.textContent = name;
    label.style.left = `${Math.min(0, wide - 4 - x - label.offsetWidth)}px`;
  }

  /** The two frames, in `root`: `point(box, name)` and `select(box, name)`, a null box for none. */
  function frames(root) {
    const mark = (cls) => {
      const made = Object.assign(document.createElement('section'), { className: cls, hidden: true });
      made.append(...['i', 'i', 'i', 'i', 'span'].map((tag) => document.createElement(tag)));
      return made;
    };
    const over = mark('over');
    const set = mark('set');
    root.append(Object.assign(document.createElement('style'), { textContent: STYLE }), over, set);
    return { point: (r, name) => put(over, r, name), select: (r, name) => put(set, r, name) };
  }

  /** `show({ pointed, selected })`: those two targets and nothing else. What is selected is never framed as pointed at too. */
  function layer() {
    let host = null;
    let marks = null;
    let watch = null;
    let pointed = null;
    let selected = null;

    const boxOf = (target) => (target?.el.isConnected ? target.rect() : null);
    function place() {
      marks?.select(boxOf(selected), selected?.name);
      marks?.point(pointed?.el === selected?.el ? null : boxOf(pointed), pointed?.name);
    }
    function clear() {
      removeEventListener('scroll', place, true);
      removeEventListener('resize', place);
      clearInterval(watch);
      host?.remove();
      host = marks = watch = null;
    }
    function show(next) {
      ({ pointed = null, selected = null } = next);
      if (!pointed && !selected) { clear(); return; }
      if (!host?.isConnected) {
        clear();
        host = document.createElement('impeccable-select');
        // The class keeps the host out of a scan's capture (content-script.js `OWN`).
        host.className = 'impeccable-select';
        host.style.cssText = 'all:initial;position:fixed;inset:0;z-index:2147483647;pointer-events:none;overflow:hidden';
        marks = frames(host.attachShadow({ mode: 'closed' }));
        document.documentElement.append(host);
        addEventListener('scroll', place, { capture: true, passive: true });
        addEventListener('resize', place);
        // What moves by itself has its frame moved.
        watch = setInterval(place, 250);
      }
      place();
    }
    return { show };
  }

  globalThis.__impeccableSelect = { frames, layer };
})();
