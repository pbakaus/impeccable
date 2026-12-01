// Live (REN-2536): the fixed check every drawn variant passes before the person sees it. It holds only rules the person
// named (Loop answer 01a22db1: polish adds borders and cards in cards), measured on the page against the original
// element. The impeccable detector is not a gate here: on Paul's blind votes it dropped more of the variants he
// preferred than of those he rejected. A variant that fails is redrawn once with the reasons, then dropped.
// A classic script for the content world; adds `checks` to globalThis.ImpeccableLive.
(() => {
  // Transparent only by its alpha channel: rgb(0, 0, 0) and color(display-p3 1 0 0) are opaque; rgba(…, 0) and "/ 0"
  // are not painted. Alpha is after a slash, or the fourth comma-separated value of rgba() and hsla().
  const painted = (c) => {
    if (c === 'transparent') return false;
    const m = c.match(/^(\w+)\(([^)]*)\)$/);
    if (!m) return true;
    const slash = m[2].split('/')[1];
    const comma = /^(rgba?|hsla?)$/.test(m[1]) ? m[2].split(',')[3] : undefined;
    const a = (slash ?? comma)?.trim();
    if (!a) return true;
    return !((a.endsWith('%') ? parseFloat(a) / 100 : parseFloat(a)) <= 0);
  };
  const shown = (el) => {
    const cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.display === 'contents' || cs.visibility === 'hidden') return false;
    const r = el.getBoundingClientRect();
    return r.width >= 40 && r.height >= 24;
  };
  // A drawn frame: a border that paints on three or more sides.
  const framed = (el) => {
    const cs = getComputedStyle(el);
    return ['Top', 'Right', 'Bottom', 'Left'].filter((s) => parseFloat(cs[`border${s}Width`]) > 0
      && !['none', 'hidden'].includes(cs[`border${s}Style`]) && painted(cs[`border${s}Color`])).length >= 3;
  };
  // The fill actually painted behind an element, skipping display:contents wrappers and transparent layers.
  const backdrop = (el) => {
    for (let p = el.parentElement; p; p = p.parentElement) {
      const cs = getComputedStyle(p);
      if (cs.display !== 'contents' && painted(cs.backgroundColor)) return cs.backgroundColor;
    }
    return 'rgb(255, 255, 255)';
  };
  const isBox = (el) => {
    if (!shown(el)) return false;
    if (framed(el)) return true;
    const cs = getComputedStyle(el);
    const ownFill = painted(cs.backgroundColor) && cs.backgroundColor !== backdrop(el);
    return ownFill && (parseFloat(cs.borderTopLeftRadius) > 0 || cs.boxShadow !== 'none');
  };

  /** The boxes `root` draws, those nested inside another, and the framed non-controls. Pass a variant's wrapper or the original. */
  function count(root) {
    const els = [...root.querySelectorAll('*')];
    if (root.getAttribute('style') !== 'display:contents') els.unshift(root);
    const boxes = els.filter(isBox);
    const nested = boxes.filter((b) => {
      for (let p = b.parentElement; p && p !== root.parentElement; p = p.parentElement) if (boxes.includes(p)) return true;
      return false;
    });
    // Inputs and buttons carry their own borders; frames around content are what clutters.
    const bordered = els.filter((el) => shown(el) && framed(el) && !['input', 'select', 'textarea', 'button'].includes(el.localName)).length;
    return { boxes: boxes.length, nested: nested.length, bordered };
  }

  const CALM = new Set(['polish', 'quieter', 'distill']);

  /** Why a variant fails against the original's counts, as short reasons for the redraw request; empty when it passes. */
  function verdict(action, original, variant) {
    const reasons = [];
    if (variant.nested > original.nested) reasons.push('adds a box inside another box');
    if (CALM.has(action) && (variant.bordered > original.bordered || variant.boxes > original.boxes)) {
      reasons.push(`${action} adds a border or container`);
    }
    return reasons;
  }

  (globalThis.ImpeccableLive ??= {}).checks = { count, verdict };
})();
